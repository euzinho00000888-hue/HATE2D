//! love.thread: cada thread roda num lua_State próprio; a conversa é por canais.
//! Os valores atravessam os canais como texto Lua (serializados em thread.lua).
use super::*;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Channel {
    items: VecDeque<Vec<u8>>,
    pushed: u64,
    popped: u64,
    bytes: usize,
}

#[derive(Default)]
struct Hub {
    channels: HashMap<String, Channel>,
    /// Quem está dentro de performAtomic, e quantas vezes.
    owner: Option<(ThreadId, u32)>,
}

struct Worker {
    running: bool,
    error: Option<String>,
    reported: bool,
}

/// O que todas as threads de um jogo compartilham.
pub struct Session {
    hub: Mutex<Hub>,
    signal: Condvar,
    pub cancel: AtomicBool,
    log: Mutex<String>,
    workers: Mutex<Vec<Worker>>,
    started: Instant,
}

/// Numa thread principal nenhuma espera passa disto, para a IDE não congelar.
const MAIN_LIMIT: f64 = 5.0;

impl Session {
    pub fn new() -> Arc<Session> {
        Arc::new(Session {
            hub: Mutex::default(),
            signal: Condvar::new(),
            cancel: AtomicBool::new(false),
            log: Mutex::default(),
            workers: Mutex::default(),
            started: Instant::now(),
        })
    }

    pub fn stop(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        self.signal.notify_all();
    }

    /// Trava o hub, esperando quem estiver em performAtomic.
    fn lock(&self) -> MutexGuard<'_, Hub> {
        let me = thread::current().id();
        let mut hub = self.hub.lock().unwrap();
        while hub.owner.is_some_and(|o| o.0 != me) && !self.cancel.load(Ordering::SeqCst) {
            hub = self.signal.wait_timeout(hub, Duration::from_millis(20)).unwrap().0;
        }
        hub
    }

    /// Espera até `done` devolver algo, o tempo acabar ou o jogo parar.
    fn until<T>(&self, timeout: f64, main: bool, mut done: impl FnMut(&mut Hub) -> Option<T>) -> Option<T> {
        let limit = match (timeout >= 0.0, main) {
            (true, true) => timeout.min(MAIN_LIMIT),
            (true, false) => timeout,
            (false, true) => MAIN_LIMIT,
            (false, false) => f64::INFINITY,
        };
        let start = Instant::now();
        let mut hub = self.lock();
        loop {
            if let Some(v) = done(&mut hub) {
                self.signal.notify_all();
                return Some(v);
            }
            if self.cancel.load(Ordering::SeqCst) || start.elapsed().as_secs_f64() >= limit {
                return None;
            }
            hub = self.signal.wait_timeout(hub, Duration::from_millis(5)).unwrap().0;
        }
    }

    pub fn take_log(&self) -> String {
        std::mem::take(&mut self.log.lock().unwrap())
    }

    /// Erros de threads ainda não entregues ao hate.threaderror.
    pub fn take_errors(&self) -> Vec<(usize, String)> {
        let mut out = Vec::new();
        for (i, w) in self.workers.lock().unwrap().iter_mut().enumerate() {
            if let (false, Some(e)) = (w.reported, &w.error) {
                out.push((i + 1, e.clone()));
                w.reported = true;
            }
        }
        out
    }
}

fn session() -> Arc<Session> {
    with_host(|h| h.session.clone())
}
fn is_thread() -> bool {
    with_host(|h| h.worker)
}

fn pop(hub: &mut Hub, name: &str) -> Option<Vec<u8>> {
    let c = hub.channels.get_mut(name)?;
    let v = c.items.pop_front()?;
    c.popped += 1;
    c.bytes -= v.len();
    Some(v)
}

unsafe fn push_option(l: *mut lua_State, v: Option<Vec<u8>>) -> c_int {
    match v {
        Some(v) => push_bytes(l, &v),
        None => lua_pushnil(l),
    }
    1
}

// (canal, valor) -> id | nil
unsafe extern "C" fn h_push(l: *mut lua_State) -> c_int {
    let (name, value) = (text(l, 1), bytes(l, 2));
    let s = session();
    let id = {
        let mut hub = s.lock();
        let c = hub.channels.entry(name).or_default();
        if c.items.len() >= 100_000 || c.bytes + value.len() > 64 * 1024 * 1024 {
            None
        } else {
            c.bytes += value.len();
            c.items.push_back(value);
            c.pushed += 1;
            Some(c.pushed)
        }
    };
    s.signal.notify_all();
    match id {
        Some(id) => lua_pushnumber(l, id as f64),
        None => lua_pushnil(l),
    }
    1
}
unsafe extern "C" fn h_pop(l: *mut lua_State) -> c_int {
    let name = text(l, 1);
    let v = pop(&mut session().lock(), &name);
    push_option(l, v)
}
unsafe extern "C" fn h_peek(l: *mut lua_State) -> c_int {
    let name = text(l, 1);
    let v = session().lock().channels.get(&name).and_then(|c| c.items.front().cloned());
    push_option(l, v)
}
unsafe extern "C" fn h_demand(l: *mut lua_State) -> c_int {
    let (name, timeout, main) = (text(l, 1), num(l, 2), !is_thread());
    let v = session().until(timeout, main, |hub| pop(hub, &name));
    push_option(l, v)
}
// (canal, id, tempo) -> já foi lido? (espera se tempo ~= 0)
unsafe extern "C" fn h_read_id(l: *mut lua_State) -> c_int {
    let (name, id, timeout, main) = (text(l, 1), num(l, 2) as u64, num(l, 3), !is_thread());
    let read = session().until(timeout, main, |hub| hub.channels.get(&name).filter(|c| c.popped >= id).map(|_| ()));
    lua_pushboolean(l, read.is_some() as c_int);
    1
}
unsafe extern "C" fn h_count(l: *mut lua_State) -> c_int {
    let name = text(l, 1);
    let n = session().lock().channels.get(&name).map_or(0, |c| c.items.len());
    lua_pushnumber(l, n as f64);
    1
}
unsafe extern "C" fn h_clear(l: *mut lua_State) -> c_int {
    let name = text(l, 1);
    let s = session();
    if let Some(c) = s.lock().channels.get_mut(&name) {
        c.popped = c.pushed;
        c.items.clear();
        c.bytes = 0;
    }
    s.signal.notify_all();
    0
}
unsafe extern "C" fn h_atomic(l: *mut lua_State) -> c_int {
    let enter = num(l, 1) != 0.0;
    let s = session();
    let me = thread::current().id();
    {
        let mut hub = s.lock();
        hub.owner = match (hub.owner, enter) {
            (Some((o, n)), true) if o == me => Some((o, n + 1)),
            (None, true) => Some((me, 1)),
            (Some((o, n)), false) if o == me && n > 1 => Some((o, n - 1)),
            (Some((o, _)), false) if o == me => None,
            (other, _) => other,
        };
    }
    s.signal.notify_all();
    0
}

// (código, nome do trecho, argumentos) -> id | nil, erro
unsafe extern "C" fn h_spawn(l: *mut lua_State) -> c_int {
    let (code, chunk, args) = (bytes(l, 1), text(l, 2), bytes(l, 3));
    let s = session();
    let (project, save) = with_host(|h| (h.project.clone(), h.save.clone()));
    let id = {
        let mut workers = s.workers.lock().unwrap();
        if workers.iter().filter(|w| w.running).count() >= 16 || workers.len() >= 10_000 {
            None
        } else {
            workers.push(Worker { running: true, error: None, reported: false });
            Some(workers.len())
        }
    };
    let Some(id) = id else {
        lua_pushnil(l);
        push_bytes(l, b"threads demais ao mesmo tempo");
        return 2;
    };
    let shared = s.clone();
    let spawned = thread::Builder::new().stack_size(4 * 1024 * 1024).spawn(move || {
        let result = run(shared.clone(), &project, &save, &code, &chunk, &args);
        let mut workers = shared.workers.lock().unwrap();
        workers[id - 1].running = false;
        if !shared.cancel.load(Ordering::SeqCst) {
            workers[id - 1].error = result.err();
        }
        shared.signal.notify_all();
    });
    if let Err(e) = spawned {
        s.workers.lock().unwrap()[id - 1] = Worker { running: false, error: Some(e.to_string()), reported: false };
    }
    lua_pushnumber(l, id as f64);
    1
}

fn run(session: Arc<Session>, project: &Path, save: &Path, code: &[u8], chunk: &str, args: &[u8]) -> Result<(), String> {
    // `session` vive até o fim desta função, então o ponteiro continua válido
    unsafe { hate_cancel_flag(session.cancel.as_ptr() as *const bool) };
    with_host(|h| {
        h.session = session.clone();
        h.worker = true;
        h.project = project.to_path_buf();
        h.save = save.to_path_buf();
        h.fonts.push(Font::new(include_bytes!("../../fonts/DejaVuSans.ttf").to_vec()).expect("fonte embutida"));
    });
    let mut game = Game::open()?;
    let name = CString::new("__thread_run").unwrap();
    unsafe {
        lua_getglobal(game.l, name.as_ptr());
        push_bytes(game.l, code);
        push_bytes(game.l, chunk.as_bytes());
        push_bytes(game.l, args);
    }
    let result = game.pcall(3);
    let printed = with_host(|h| std::mem::take(&mut h.log));
    let mut log = session.log.lock().unwrap();
    if log.len() < 100_000 {
        log.push_str(&printed);
    }
    result
}

// (id) -> rodando?, erro
unsafe extern "C" fn h_status(l: *mut lua_State) -> c_int {
    let id = num(l, 1) as usize;
    let s = session();
    let workers = s.workers.lock().unwrap();
    let w = id.checked_sub(1).and_then(|i| workers.get(i));
    lua_pushboolean(l, w.is_some_and(|w| w.running) as c_int);
    match w.and_then(|w| w.error.as_ref()) {
        Some(e) => push_bytes(l, e.as_bytes()),
        None => lua_pushnil(l),
    }
    2
}
unsafe extern "C" fn h_wait(l: *mut lua_State) -> c_int {
    let (id, main) = (num(l, 1) as usize, !is_thread());
    let s = session();
    let start = Instant::now();
    loop {
        let running = id.checked_sub(1).and_then(|i| s.workers.lock().unwrap().get(i).map(|w| w.running)).unwrap_or(false);
        if !running || s.cancel.load(Ordering::SeqCst) || (main && start.elapsed().as_secs_f64() > MAIN_LIMIT) {
            return 0;
        }
        thread::sleep(Duration::from_millis(2));
    }
}
// só tem efeito dentro de uma thread
unsafe extern "C" fn h_sleep(l: *mut lua_State) -> c_int {
    if is_thread() {
        let end = Instant::now() + Duration::from_secs_f64(num(l, 1).clamp(0.0, 3600.0));
        let s = session();
        while Instant::now() < end && !s.cancel.load(Ordering::SeqCst) {
            thread::sleep(end.saturating_duration_since(Instant::now()).min(Duration::from_millis(10)));
        }
    }
    0
}
unsafe extern "C" fn h_clock(l: *mut lua_State) -> c_int {
    lua_pushnumber(l, session().started.elapsed().as_secs_f64());
    1
}

pub(super) const FUNCTIONS: &[(&str, CFunction)] = &[
    ("ch_push", h_push), ("ch_pop", h_pop), ("ch_peek", h_peek), ("ch_demand", h_demand), ("ch_read", h_read_id),
    ("ch_count", h_count), ("ch_clear", h_clear), ("ch_atomic", h_atomic), ("th_spawn", h_spawn),
    ("th_status", h_status), ("th_wait", h_wait), ("th_sleep", h_sleep), ("th_clock", h_clock),
];
