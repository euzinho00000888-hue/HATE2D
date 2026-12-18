//! Shaders de pixel no estilo do LÖVE: um subconjunto de GLSL interpretado na CPU.
//! Pixel e vértice. Sem struct nem macros com argumentos.
use crate::gfx::Image;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    F,
    I,
    B,
    Mat2,
    /// mat3 e mat4 não cabem no valor: v[0] é o índice na lista de matrizes.
    Mat3,
    Mat4,
    Sampler,
}

#[derive(Clone, Copy, Debug)]
pub struct Value {
    k: Kind,
    n: u8,
    v: [f32; 4],
}

impl Value {
    fn f(x: f32) -> Value {
        Value { k: Kind::F, n: 1, v: [x, 0.0, 0.0, 0.0] }
    }
    fn i(x: f32) -> Value {
        Value { k: Kind::I, n: 1, v: [x.trunc(), 0.0, 0.0, 0.0] }
    }
    fn b(x: bool) -> Value {
        Value { k: Kind::B, n: 1, v: [x as u8 as f32, 0.0, 0.0, 0.0] }
    }
    fn vec(n: u8, v: [f32; 4]) -> Value {
        Value { k: Kind::F, n, v }
    }
    fn zero(t: Type) -> Value {
        Value { k: t.k, n: t.n, v: [0.0; 4] }
    }
    /// Componente, repetindo o escalar.
    fn at(&self, i: usize) -> f32 {
        self.v[if self.n == 1 { 0 } else { i.min(3) }]
    }
    fn truth(&self) -> bool {
        self.v[0] != 0.0
    }
}

#[derive(Clone, Copy)]
struct Type {
    k: Kind,
    n: u8,
}

fn type_name(s: &str) -> Option<Type> {
    let t = |k, n| Some(Type { k, n });
    match s {
        "float" | "number" => t(Kind::F, 1),
        "int" | "uint" => t(Kind::I, 1),
        "bool" => t(Kind::B, 1),
        "vec2" => t(Kind::F, 2),
        "vec3" => t(Kind::F, 3),
        "vec4" => t(Kind::F, 4),
        "ivec2" => t(Kind::I, 2),
        "ivec3" => t(Kind::I, 3),
        "ivec4" => t(Kind::I, 4),
        "bvec2" => t(Kind::B, 2),
        "bvec3" => t(Kind::B, 3),
        "bvec4" => t(Kind::B, 4),
        "mat2" => t(Kind::Mat2, 4),
        "mat3" => t(Kind::Mat3, 1),
        "mat4" => t(Kind::Mat4, 1),
        "Image" | "sampler2D" => t(Kind::Sampler, 1),
        "void" => t(Kind::F, 0),
        _ => None,
    }
}

// ---------------------------------------------------------------- léxico
#[derive(Clone, PartialEq, Debug)]
enum Token {
    Name(String),
    Num(f32, bool),
    Op(&'static str),
}

const OPS: [&str; 45] = [
    "<<=", ">>=", "++", "--", "+=", "-=", "*=", "/=", "%=", "==", "!=", "<=", ">=", "&&", "||", "^^", "<<", ">>", "+", "-", "*",
    "/", "%", "=", "<", ">", "!", "?", ":", ";", ",", ".", "(", ")", "{", "}", "[", "]", "&", "|", "^", "~", "#", "@", "$",
];

fn lex_line(line: &str, out: &mut Vec<Token>) -> Result<(), String> {
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let s = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            out.push(Token::Name(line[s..i].into()));
        } else if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let s = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'.' || (matches!(b[i], b'+' | b'-') && matches!(b[i - 1], b'e' | b'E'))) {
                i += 1;
            }
            let text = line[s..i].trim_end_matches(['f', 'F', 'u', 'U']);
            let float = text.contains(['.', 'e', 'E']) || line[s..i].ends_with(['f', 'F']);
            let value = if let Some(hex) = text.strip_prefix("0x") {
                u32::from_str_radix(hex, 16).ok().map(|v| v as f32)
            } else {
                text.parse().ok()
            };
            out.push(Token::Num(value.ok_or_else(|| format!("número inválido '{text}'"))?, float));
        } else {
            let op = OPS.iter().find(|op| line[i..].starts_with(**op)).ok_or("caractere inválido")?;
            out.push(Token::Op(op));
            i += op.len();
        }
    }
    Ok(())
}

/// Tira comentários, aplica #define/#ifdef (com PIXEL definido) e devolve (token, linha).
fn tokenize(src: &str, stage: &str) -> Result<Vec<(Token, u32)>, String> {
    let mut clean = String::new();
    let mut chars = src.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '/' && chars.peek() == Some(&'/') {
            for c in chars.by_ref() {
                if c == '\n' {
                    clean.push('\n');
                    break;
                }
            }
        } else if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            let mut prev = ' ';
            for c in chars.by_ref() {
                if c == '\n' {
                    clean.push('\n');
                }
                if prev == '*' && c == '/' {
                    break;
                }
                prev = c;
            }
        } else {
            clean.push(c);
        }
    }
    let mut defines: HashMap<String, Vec<Token>> = HashMap::new();
    defines.insert(stage.into(), Vec::new());
    let mut active: Vec<bool> = Vec::new();
    let mut out = Vec::new();
    for (number, line) in clean.lines().enumerate() {
        let number = number as u32 + 1;
        let trimmed = line.trim();
        let live = active.iter().all(|&a| a);
        if let Some(rest) = trimmed.strip_prefix('#') {
            let mut words = rest.split_whitespace();
            let cmd = words.next().unwrap_or("");
            let arg = words.next().unwrap_or("");
            let name = arg.trim_start_matches("defined(").trim_end_matches(')');
            match cmd {
                "ifdef" => active.push(defines.contains_key(name)),
                "ifndef" => active.push(!defines.contains_key(name)),
                "if" if arg.starts_with("defined(") => active.push(defines.contains_key(name)),
                "if" if arg.starts_with("!defined(") => active.push(!defines.contains_key(arg.trim_start_matches("!defined(").trim_end_matches(')'))),
                "if" => return Err(format!("linha {number}: só '#if defined(X)' é suportado")),
                "else" => *active.last_mut().ok_or("#else sem #if")? ^= true,
                "endif" => {
                    active.pop().ok_or("#endif sem #if")?;
                }
                "define" if live => {
                    if arg.contains('(') {
                        return Err(format!("linha {number}: macros com argumentos não são suportadas"));
                    }
                    let mut body = Vec::new();
                    let after = rest.trim_start().strip_prefix("define").unwrap_or("").trim_start();
                    lex_line(after.strip_prefix(arg).unwrap_or(""), &mut body)?;
                    let body = expand(body, &defines);
                    defines.insert(arg.into(), body);
                }
                _ => {}
            }
        } else if live {
            let mut tokens = Vec::new();
            lex_line(line, &mut tokens).map_err(|e| format!("linha {number}: {e}"))?;
            out.extend(expand(tokens, &defines).into_iter().map(|t| (t, number)));
            if out.len() > 40_000 {
                return Err("shader grande demais".into());
            }
        }
    }
    Ok(out)
}

fn expand(tokens: Vec<Token>, defines: &HashMap<String, Vec<Token>>) -> Vec<Token> {
    let mut out = Vec::new();
    for t in tokens {
        match &t {
            Token::Name(n) if defines.get(n).is_some_and(|d| !d.is_empty()) => out.extend(defines[n].iter().take(256).cloned()),
            _ => out.push(t),
        }
    }
    out
}

// ---------------------------------------------------------------- árvore
#[derive(Clone, Copy)]
enum Builtin {
    Abs, Sign, Floor, Ceil, Fract, Mod, Min, Max, Clamp, Mix, Step, Smoothstep, Sqrt, Inversesqrt, Pow, Exp, Log, Exp2, Log2,
    Sin, Cos, Tan, Asin, Acos, Atan, Radians, Degrees, Length, Distance, Dot, Cross, Normalize, Reflect, Texel, Round, Trunc,
    Transpose, Any, All, Not, LessThan, LessThanEqual, GreaterThan, GreaterThanEqual, Equal, NotEqual,
}

fn builtin(name: &str) -> Option<(Builtin, usize, usize)> {
    use Builtin::*;
    Some(match name {
        "abs" => (Abs, 1, 1), "sign" => (Sign, 1, 1), "floor" => (Floor, 1, 1), "ceil" => (Ceil, 1, 1),
        "fract" => (Fract, 1, 1), "mod" => (Mod, 2, 2), "min" => (Min, 2, 2), "max" => (Max, 2, 2),
        "clamp" => (Clamp, 3, 3), "mix" => (Mix, 3, 3), "step" => (Step, 2, 2), "smoothstep" => (Smoothstep, 3, 3),
        "sqrt" => (Sqrt, 1, 1), "inversesqrt" => (Inversesqrt, 1, 1), "pow" => (Pow, 2, 2), "exp" => (Exp, 1, 1),
        "log" => (Log, 1, 1), "exp2" => (Exp2, 1, 1), "log2" => (Log2, 1, 1), "sin" => (Sin, 1, 1),
        "cos" => (Cos, 1, 1), "tan" => (Tan, 1, 1), "asin" => (Asin, 1, 1), "acos" => (Acos, 1, 1),
        "atan" => (Atan, 1, 2), "radians" => (Radians, 1, 1), "degrees" => (Degrees, 1, 1), "length" => (Length, 1, 1),
        "distance" => (Distance, 2, 2), "dot" => (Dot, 2, 2), "cross" => (Cross, 2, 2), "normalize" => (Normalize, 1, 1),
        "reflect" => (Reflect, 2, 2), "Texel" | "texture2D" | "texture" => (Texel, 2, 2), "round" => (Round, 1, 1),
        "trunc" => (Trunc, 1, 1), "transpose" => (Transpose, 1, 1), "any" => (Any, 1, 1), "all" => (All, 1, 1), "not" => (Not, 1, 1),
        "lessThan" => (LessThan, 2, 2), "lessThanEqual" => (LessThanEqual, 2, 2), "greaterThan" => (GreaterThan, 2, 2),
        "greaterThanEqual" => (GreaterThanEqual, 2, 2), "equal" => (Equal, 2, 2), "notEqual" => (NotEqual, 2, 2),
        _ => return None,
    })
}

struct LValue {
    slot: usize,
    /// Índice de array (e o tamanho).
    element: Option<(Box<Expr>, usize)>,
    swizzle: Option<Vec<usize>>,
    component: Option<Box<Expr>>,
}

enum Expr {
    Const(Value),
    Load(usize),
    Element(usize, usize, Box<Expr>),
    Swizzle(Box<Expr>, Vec<usize>),
    Index(Box<Expr>, Box<Expr>),
    Neg(Box<Expr>),
    Not(Box<Expr>),
    Binary(&'static str, Box<Expr>, Box<Expr>),
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>),
    Assign(Box<LValue>, Option<&'static str>, Box<Expr>),
    Step(Box<LValue>, f32, bool),
    Construct(Type, Vec<Expr>),
    Builtin(Builtin, Vec<Expr>),
    Call(usize, Vec<Expr>, Vec<(usize, LValue)>),
    Comma(Box<Expr>, Box<Expr>),
}

enum Stmt {
    Expr(Expr),
    Decl(usize, Option<Expr>, Type),
    Array(usize, usize, Vec<Expr>, Type),
    If(Expr, Box<Stmt>, Option<Box<Stmt>>),
    Loop { init: Option<Box<Stmt>>, cond: Option<Expr>, step: Option<Expr>, body: Box<Stmt>, check_first: bool },
    Return(Option<Expr>),
    Break,
    Continue,
    Discard,
    Block(Vec<Stmt>),
}

struct Function {
    params: Vec<(usize, Type, bool)>,
    body: Stmt,
    ret: Type,
}

#[derive(Clone)]
struct Uniform {
    slot: usize,
    kind: Type,
    len: usize,
}

#[derive(Clone, Copy)]
struct Symbol {
    slot: usize,
    array: Option<usize>,
    readonly: bool,
}

struct Parser {
    tokens: Vec<(Token, u32)>,
    pos: usize,
    depth: u32,
    scopes: Vec<HashMap<String, Symbol>>,
    slots: usize,
    functions: Vec<Function>,
    names: HashMap<String, usize>,
    constants: HashMap<usize, Value>,
    /// Último qualificador: varying (true) ou attribute (false).
    storage: Option<bool>,
}

type R<T> = Result<T, String>;

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos).map(|t| &t.0)
    }
    fn err<T>(&self, message: impl std::fmt::Display) -> R<T> {
        let line = self.tokens.get(self.pos.min(self.tokens.len().saturating_sub(1))).map_or(0, |t| t.1);
        Err(format!("shader, linha {line}: {message}"))
    }
    fn next(&mut self) -> R<Token> {
        let Some(t) = self.peek().cloned() else { return self.err("fim inesperado") };
        self.pos += 1;
        Ok(t)
    }
    fn eat(&mut self, op: &str) -> bool {
        let hit = matches!(self.peek(), Some(Token::Op(o)) if *o == op);
        self.pos += hit as usize;
        hit
    }
    fn word(&mut self, name: &str) -> bool {
        let hit = matches!(self.peek(), Some(Token::Name(n)) if n == name);
        self.pos += hit as usize;
        hit
    }
    fn expect(&mut self, op: &str) -> R<()> {
        if self.eat(op) {
            Ok(())
        } else {
            self.err(format!("esperava '{op}'"))
        }
    }
    fn name(&mut self) -> R<String> {
        match self.next()? {
            Token::Name(n) => Ok(n),
            _ => self.err("esperava um nome"),
        }
    }
    fn qualifiers(&mut self) -> (bool, bool) {
        let (mut uniform, mut constant) = (false, false);
        self.storage = None;
        loop {
            if self.word("extern") || self.word("uniform") {
                uniform = true;
            } else if self.word("const") {
                constant = true;
            } else if self.word("varying") {
                self.storage = Some(true);
            } else if self.word("attribute") {
                self.storage = Some(false);
            } else if !(self.word("highp") || self.word("mediump") || self.word("lowp")) {
                return (uniform, constant);
            }
        }
    }
    fn qualifiers_after(&mut self) {
        while self.word("highp") || self.word("mediump") || self.word("lowp") {}
    }
    fn peek_type(&self) -> Option<Type> {
        match self.peek() {
            Some(Token::Name(n)) => type_name(n),
            _ => None,
        }
    }
    fn declare(&mut self, name: String, size: usize, array: Option<usize>, readonly: bool) -> R<usize> {
        let slot = self.slots;
        self.slots += size;
        if self.slots > 2048 {
            return self.err("variáveis demais");
        }
        self.scopes.last_mut().unwrap().insert(name, Symbol { slot, array, readonly });
        Ok(slot)
    }
    fn lookup(&self, name: &str) -> Option<Symbol> {
        self.scopes.iter().rev().find_map(|s| s.get(name).copied())
    }
    fn array_size(&mut self) -> R<Option<usize>> {
        if !self.eat("[") {
            return Ok(None);
        }
        if self.eat("]") {
            return Ok(Some(0));
        }
        let e = self.ternary()?;
        self.expect("]")?;
        match e {
            Expr::Const(v) if v.v[0] >= 1.0 && v.v[0] <= 256.0 => Ok(Some(v.v[0] as usize)),
            _ => self.err("tamanho de array precisa ser uma constante de 1 a 256"),
        }
    }

    // expressões
    fn expression(&mut self) -> R<Expr> {
        let mut e = self.assignment()?;
        while self.eat(",") {
            e = Expr::Comma(Box::new(e), Box::new(self.assignment()?));
        }
        Ok(e)
    }
    fn assignment(&mut self) -> R<Expr> {
        let left = self.ternary()?;
        for (token, op) in [("=", None), ("+=", Some("+")), ("-=", Some("-")), ("*=", Some("*")), ("/=", Some("/")), ("%=", Some("%"))] {
            if self.eat(token) {
                let target = self.lvalue(left)?;
                return Ok(Expr::Assign(Box::new(target), op, Box::new(self.assignment()?)));
            }
        }
        Ok(left)
    }
    fn writable(&self, slot: usize) -> R<()> {
        if self.scopes.iter().any(|s| s.values().any(|v| v.slot == slot && v.readonly)) {
            return self.err("não dá para alterar uniform nem const");
        }
        Ok(())
    }
    fn lvalue(&mut self, e: Expr) -> R<LValue> {
        let simple = |slot| LValue { slot, element: None, swizzle: None, component: None };
        let value = match e {
            Expr::Load(slot) => simple(slot),
            Expr::Element(slot, len, i) => LValue { element: Some((i, len)), ..simple(slot) },
            Expr::Swizzle(inner, s) => {
                let mut l = self.lvalue(*inner)?;
                if l.component.is_some() {
                    return self.err("atribuição não suportada");
                }
                l.swizzle = Some(match l.swizzle {
                    Some(old) => s.iter().map(|&i| old[i.min(old.len() - 1)]).collect(),
                    None => s,
                });
                l
            }
            Expr::Index(inner, i) => {
                let mut l = self.lvalue(*inner)?;
                if l.swizzle.is_some() || l.component.is_some() {
                    return self.err("atribuição não suportada");
                }
                l.component = Some(i);
                l
            }
            _ => return self.err("isso não pode receber valor"),
        };
        self.writable(value.slot)?;
        Ok(value)
    }
    fn ternary(&mut self) -> R<Expr> {
        let c = self.binary(0)?;
        if !self.eat("?") {
            return Ok(c);
        }
        let a = self.assignment()?;
        self.expect(":")?;
        let b = self.assignment()?;
        Ok(Expr::Ternary(Box::new(c), Box::new(a), Box::new(b)))
    }
    fn binary(&mut self, level: usize) -> R<Expr> {
        const LEVELS: [&[&str]; 11] =
            [&["||"], &["^^"], &["&&"], &["|"], &["^"], &["&"], &["==", "!="], &["<", ">", "<=", ">="], &["<<", ">>"], &["+", "-"], &["*", "/", "%"]];
        if level == LEVELS.len() {
            return self.unary();
        }
        let mut e = self.binary(level + 1)?;
        let mut chain = 0;
        while let Some(op) = match self.peek() {
            Some(Token::Op(o)) => LEVELS[level].iter().find(|l| *l == o).copied(),
            _ => None,
        } {
            self.pos += 1;
            chain += 1;
            if chain > 200 {
                return self.err("expressão longa demais");
            }
            e = Expr::Binary(op, Box::new(e), Box::new(self.binary(level + 1)?));
        }
        Ok(e)
    }
    fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        self.depth += 1;
        if self.depth > 64 {
            return self.err("código aninhado demais");
        }
        let r = f(self);
        self.depth -= 1;
        r
    }
    fn unary(&mut self) -> R<Expr> {
        self.nested(|p| {
            if p.eat("-") {
                return Ok(match p.unary()? {
                    Expr::Const(mut v) => {
                        v.v = v.v.map(|x| -x);
                        Expr::Const(v)
                    }
                    e => Expr::Neg(Box::new(e)),
                });
            }
            if p.eat("+") {
                return p.unary();
            }
            if p.eat("!") {
                return Ok(Expr::Not(Box::new(p.unary()?)));
            }
            for (op, d) in [("++", 1.0), ("--", -1.0)] {
                if p.eat(op) {
                    let e = p.unary()?;
                    return Ok(Expr::Step(Box::new(p.lvalue(e)?), d, true));
                }
            }
            p.postfix()
        })
    }
    fn postfix(&mut self) -> R<Expr> {
        let mut e = self.primary()?;
        loop {
            if self.eat(".") {
                let field = self.name()?;
                let set = ["xyzw", "rgba", "stpq"].iter().find(|s| field.chars().all(|c| s.contains(c)));
                let Some(set) = set.filter(|_| field.len() <= 4) else { return self.err(format!("campo desconhecido '.{field}'")) };
                e = Expr::Swizzle(Box::new(e), field.chars().map(|c| set.find(c).unwrap()).collect());
            } else if self.eat("[") {
                let i = self.expression()?;
                self.expect("]")?;
                e = Expr::Index(Box::new(e), Box::new(i));
            } else if self.eat("++") {
                e = Expr::Step(Box::new(self.lvalue(e)?), 1.0, false);
            } else if self.eat("--") {
                e = Expr::Step(Box::new(self.lvalue(e)?), -1.0, false);
            } else {
                return Ok(e);
            }
        }
    }
    fn arguments(&mut self) -> R<Vec<Expr>> {
        self.expect("(")?;
        let mut args = Vec::new();
        if self.eat(")") || (self.word("void") && self.eat(")")) {
            return Ok(args);
        }
        loop {
            args.push(self.assignment()?);
            if args.len() > 16 {
                return self.err("argumentos demais");
            }
            if !self.eat(",") {
                self.expect(")")?;
                return Ok(args);
            }
        }
    }
    fn primary(&mut self) -> R<Expr> {
        match self.next()? {
            Token::Num(v, float) => Ok(Expr::Const(if float { Value::f(v) } else { Value::i(v) })),
            Token::Op("(") => {
                let e = self.expression()?;
                self.expect(")")?;
                Ok(e)
            }
            Token::Name(n) if n == "true" || n == "false" => Ok(Expr::Const(Value::b(n == "true"))),
            Token::Name(n) => {
                if let Some(t) = type_name(&n) {
                    let args = self.arguments()?;
                    if args.is_empty() || t.n == 0 || t.k == Kind::Sampler {
                        return self.err("construtor inválido");
                    }
                    return Ok(Expr::Construct(t, args));
                }
                if matches!(self.peek(), Some(Token::Op("("))) {
                    return self.call(&n);
                }
                let Some(s) = self.lookup(&n) else {
                    return self.err(format!("nome desconhecido '{n}'"));
                };
                if let Some(len) = s.array {
                    self.expect("[")?;
                    let i = self.expression()?;
                    self.expect("]")?;
                    return Ok(Expr::Element(s.slot, len, Box::new(i)));
                }
                // constantes literais são resolvidas já na compilação
                if let Some(v) = self.constants.get(&s.slot) {
                    return Ok(Expr::Const(*v));
                }
                Ok(Expr::Load(s.slot))
            }
            _ => self.err("expressão inválida"),
        }
    }
    fn call(&mut self, name: &str) -> R<Expr> {
        if let Some(&f) = self.names.get(name) {
            let args = self.arguments()?;
            if args.len() != self.functions[f].params.len() {
                return self.err(format!("'{name}' recebeu a quantidade errada de argumentos"));
            }
            // parâmetros out/inout devolvem o valor ao argumento
            let mut kept = Vec::new();
            let mut outs = Vec::new();
            for (i, arg) in args.into_iter().enumerate() {
                if self.functions[f].params[i].2 {
                    let (read, write) = self.duplicate(arg)?;
                    outs.push((self.functions[f].params[i].0, write));
                    kept.push(read);
                } else {
                    kept.push(arg);
                }
            }
            return Ok(Expr::Call(f, kept, outs));
        }
        let Some((b, min, max)) = builtin(name) else { return self.err(format!("função desconhecida '{name}' (declare antes de usar)")) };
        let args = self.arguments()?;
        if args.len() < min || args.len() > max {
            return self.err(format!("'{name}' recebeu a quantidade errada de argumentos"));
        }
        Ok(Expr::Builtin(b, args))
    }

    /// Argumento "out": só variáveis inteiras (com ou sem swizzle).
    fn duplicate(&mut self, arg: Expr) -> R<(Expr, LValue)> {
        let read = match &arg {
            Expr::Load(s) => Expr::Load(*s),
            Expr::Swizzle(e, sw) => match **e {
                Expr::Load(s) => Expr::Swizzle(Box::new(Expr::Load(s)), sw.clone()),
                _ => return self.err("argumento out precisa ser uma variável"),
            },
            _ => return self.err("argumento out precisa ser uma variável"),
        };
        Ok((read, self.lvalue(arg)?))
    }

    // instruções
    fn declaration(&mut self, t: Type, constant: bool) -> R<Stmt> {
        let mut list = Vec::new();
        loop {
            let after_type = self.array_size()?;
            let name = self.name()?;
            let size = self.array_size()?.or(after_type);
            if let Some(mut len) = size {
                let mut items = Vec::new();
                if self.eat("=") {
                    let n = self.name()?;
                    if type_name(&n).is_none() {
                        return self.err("inicialize arrays com tipo[](...)");
                    }
                    self.array_size()?;
                    self.expect("(")?;
                    loop {
                        items.push(self.assignment()?);
                        if items.len() > 256 {
                            return self.err("array grande demais");
                        }
                        if !self.eat(",") {
                            break;
                        }
                    }
                    self.expect(")")?;
                    if len == 0 {
                        len = items.len();
                    }
                }
                if len == 0 || items.len() > len {
                    return self.err("tamanho de array inválido");
                }
                let slot = self.declare(name, len, Some(len), constant)?;
                list.push(Stmt::Array(slot, len, items, t));
            } else {
                let init = if self.eat("=") { Some(self.assignment()?) } else { None };
                let slot = self.declare(name, 1, None, constant)?;
                if constant {
                    if let Some(Expr::Const(v)) = &init {
                        self.constants.insert(slot, convert(t, *v));
                    }
                }
                list.push(Stmt::Decl(slot, init, t));
            }
            if !self.eat(",") {
                break;
            }
        }
        self.expect(";")?;
        Ok(if list.len() == 1 { list.pop().unwrap() } else { Stmt::Block(list) })
    }
    fn scoped<T>(&mut self, f: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        self.scopes.push(HashMap::new());
        let r = self.nested(f);
        self.scopes.pop();
        r
    }
    fn condition(&mut self) -> R<Expr> {
        self.expect("(")?;
        let c = self.expression()?;
        self.expect(")")?;
        Ok(c)
    }
    fn statement(&mut self) -> R<Stmt> {
        if self.eat("{") {
            return self.scoped(|p| {
                let mut list = Vec::new();
                while !p.eat("}") {
                    list.push(p.statement()?);
                }
                Ok(Stmt::Block(list))
            });
        }
        if self.eat(";") {
            return Ok(Stmt::Block(Vec::new()));
        }
        if self.word("if") {
            let c = self.condition()?;
            let a = self.scoped(|p| p.statement())?;
            let b = if self.word("else") { Some(Box::new(self.scoped(|p| p.statement())?)) } else { None };
            return Ok(Stmt::If(c, Box::new(a), b));
        }
        if self.word("for") {
            return self.scoped(|p| {
                p.expect("(")?;
                let init = Box::new(p.statement()?);
                let cond = if p.eat(";") { None } else { Some(p.expression()?) };
                if cond.is_some() {
                    p.expect(";")?;
                }
                let step = if p.eat(")") { None } else { Some(p.expression()?) };
                if step.is_some() {
                    p.expect(")")?;
                }
                let body = Box::new(p.statement()?);
                Ok(Stmt::Loop { init: Some(init), cond, step, body, check_first: true })
            });
        }
        if self.word("while") {
            let c = self.condition()?;
            let body = Box::new(self.scoped(|p| p.statement())?);
            return Ok(Stmt::Loop { init: None, cond: Some(c), step: None, body, check_first: true });
        }
        if self.word("do") {
            let body = Box::new(self.scoped(|p| p.statement())?);
            if !self.word("while") {
                return self.err("esperava 'while'");
            }
            let c = self.condition()?;
            self.expect(";")?;
            return Ok(Stmt::Loop { init: None, cond: Some(c), step: None, body, check_first: false });
        }
        if self.word("return") {
            if self.eat(";") {
                return Ok(Stmt::Return(None));
            }
            let e = self.expression()?;
            self.expect(";")?;
            return Ok(Stmt::Return(Some(e)));
        }
        for (word, stmt) in [("break", Stmt::Break), ("continue", Stmt::Continue), ("discard", Stmt::Discard)] {
            if self.word(word) {
                self.expect(";")?;
                return Ok(stmt);
            }
        }
        let (_, constant) = self.qualifiers();
        if let Some(t) = self.peek_type() {
            // "float x" é declaração; "vec2(...)" é expressão
            if !matches!(self.tokens.get(self.pos + 1), Some((Token::Op("("), _))) {
                self.pos += 1;
                return self.declaration(t, constant);
            }
        }
        let e = self.expression()?;
        self.expect(";")?;
        Ok(Stmt::Expr(e))
    }
}

/// Converte um valor para o tipo da variável.
fn convert(t: Type, v: Value) -> Value {
    let mut out = Value { k: t.k, n: t.n, v: v.v };
    if v.n == 1 && t.n > 1 && t.k != Kind::Mat2 {
        out.v = [v.v[0]; 4];
    }
    if t.k == Kind::I {
        out.v = out.v.map(f32::trunc);
    }
    out
}

/// Um estágio (vértice ou pixel) já compilado.
struct Program {
    functions: Vec<Function>,
    globals: Vec<Stmt>,
    uniforms: HashMap<String, Uniform>,
    entry: usize,
    slots: Vec<Value>,
    /// Matrizes 3x3 e 4x4 (por linhas). As primeiras `fixed` são zero e os uniforms.
    mats: Vec<[f32; 16]>,
    fixed: usize,
    /// Imagens enviadas com send(); o sampler guarda o índice + 1.
    textures: Vec<Rc<Image>>,
    builtins: HashMap<&'static str, usize>,
    attributes: Vec<(String, usize, Type)>,
    varyings: Vec<(String, usize, Type)>,
}

const BUILTINS: [(&str, &str); 11] = [
    ("love_ScreenSize", "vec4"), ("love_PixelCoord", "vec2"), ("VertexPosition", "vec4"), ("VertexTexCoord", "vec4"),
    ("VertexColor", "vec4"), ("ConstantColor", "vec4"), ("VaryingTexCoord", "vec4"), ("VaryingColor", "vec4"),
    ("TransformProjectionMatrix", "mat4"), ("TransformMatrix", "mat4"), ("ProjectionMatrix", "mat4"),
];

impl Program {
    /// None se o código não tiver a função de entrada deste estágio.
    fn compile(source: &str, stage: &str, entry_name: &str, params: usize) -> Result<Option<Program>, String> {
        let tokens = tokenize(source, stage)?;
        if !tokens.iter().any(|t| matches!(&t.0, Token::Name(n) if n == entry_name)) {
            return Ok(None);
        }
        let mut p = Parser {
            tokens,
            pos: 0,
            depth: 0,
            scopes: vec![HashMap::new()],
            slots: 0,
            functions: Vec::new(),
            names: HashMap::new(),
            constants: HashMap::new(),
            storage: None,
        };
        let mut builtins = HashMap::new();
        for (name, _) in BUILTINS {
            builtins.insert(name, p.declare(name.into(), 1, None, false)?);
        }
        let (mut globals, mut uniforms) = (Vec::new(), HashMap::new());
        let (mut attributes, mut varyings) = (Vec::new(), Vec::new());
        while p.peek().is_some() {
            if p.word("precision") {
                while !p.eat(";") {
                    p.next()?;
                }
                continue;
            }
            if p.eat(";") {
                continue;
            }
            let (uniform, constant) = p.qualifiers();
            let Some(t) = p.peek_type() else {
                return p.err("esperava uma declaração (struct não é suportado)");
            };
            p.pos += 1;
            p.qualifiers_after();
            let is_function = matches!(p.tokens.get(p.pos + 1), Some((Token::Op("("), _)));
            if uniform {
                loop {
                    let after_type = p.array_size()?;
                    let name = p.name()?;
                    let size = p.array_size()?.or(after_type);
                    let len = size.unwrap_or(1).max(1);
                    let slot = p.declare(name.clone(), len, size, true)?;
                    uniforms.insert(name, Uniform { slot, kind: t, len });
                    if !p.eat(",") {
                        break;
                    }
                }
                p.expect(";")?;
            } else if let (Some(varying), false) = (p.storage, is_function) {
                loop {
                    let name = p.name()?;
                    let slot = p.declare(name.clone(), 1, None, false)?;
                    if matches!(t.k, Kind::Mat3 | Kind::Mat4 | Kind::Sampler) {
                        return p.err("varying/attribute precisa ser número ou vetor");
                    }
                    if varying { &mut varyings } else { &mut attributes }.push((name, slot, t));
                    if !p.eat(",") {
                        break;
                    }
                }
                p.expect(";")?;
            } else if is_function {
                let name = p.name()?;
                p.expect("(")?;
                p.scopes.push(HashMap::new());
                let mut list = Vec::new();
                if !p.eat(")") && !(p.word("void") && p.eat(")")) {
                    loop {
                        p.qualifiers();
                        let out = p.word("out") || p.word("inout");
                        if !out {
                            p.word("in");
                        }
                        p.qualifiers();
                        let Some(t) = p.peek_type() else { return p.err("tipo de parâmetro desconhecido") };
                        p.pos += 1;
                        let name = p.name()?;
                        list.push((p.declare(name, 1, None, false)?, t, out));
                        if !p.eat(",") {
                            p.expect(")")?;
                            break;
                        }
                    }
                }
                if p.eat(";") {
                    p.scopes.pop();
                    continue;
                }
                if !matches!(p.peek(), Some(Token::Op("{"))) {
                    return p.err("esperava '{'");
                }
                let body = p.statement()?;
                p.scopes.pop();
                // registrada só agora: sem recursão, como no GLSL
                p.names.insert(name, p.functions.len());
                p.functions.push(Function { params: list, body, ret: t });
            } else {
                globals.push(p.declaration(t, constant)?);
            }
        }
        let Some(&entry) = p.names.get(entry_name) else { return Ok(None) };
        if p.functions[entry].params.len() != params {
            return Err(format!("{entry_name} precisa de {params} parâmetros"));
        }
        let mut slots = vec![Value::f(0.0); p.slots];
        let mut mats = vec![[0.0; 16]];
        for (_, slot, t) in attributes.iter().chain(&varyings) {
            slots[*slot] = Value::zero(*t);
        }
        for (name, type_) in BUILTINS {
            let t = type_name(type_).unwrap();
            slots[builtins[name]] = Value::zero(t);
        }
        for u in uniforms.values() {
            for i in 0..u.len {
                let mut v = Value::zero(u.kind);
                if matches!(u.kind.k, Kind::Mat3 | Kind::Mat4) {
                    v.v[0] = mats.len() as f32;
                    mats.push([0.0; 16]);
                }
                slots[u.slot + i] = v;
            }
        }
        // matrizes prontas do LÖVE, preenchidas a cada desenho
        for name in ["TransformProjectionMatrix", "TransformMatrix", "ProjectionMatrix"] {
            slots[builtins[name]].v[0] = mats.len() as f32;
            mats.push(IDENTITY);
        }
        let fixed = mats.len();
        Ok(Some(Program {
            functions: p.functions,
            globals,
            uniforms,
            entry,
            slots,
            mats,
            fixed,
            textures: Vec::new(),
            builtins,
            attributes,
            varyings,
        }))
    }

    fn send(&mut self, name: &str, data: &[f32]) -> Result<(), String> {
        let Some(u) = self.uniforms.get(name).cloned() else { return Ok(()) };
        if u.kind.k == Kind::Sampler {
            return Err(format!("'{name}' espera uma imagem"));
        }
        let n = match u.kind.k {
            Kind::Mat3 => 9,
            Kind::Mat4 => 16,
            _ => u.kind.n as usize,
        };
        if data.len() < n || data.len() % n != 0 || data.len() / n > u.len {
            return Err(format!("'{name}' recebeu {} números, mas cada valor tem {n}", data.len()));
        }
        for (i, chunk) in data.chunks(n).enumerate() {
            if matches!(u.kind.k, Kind::Mat3 | Kind::Mat4) {
                // como no LÖVE, a tabela vem linha por linha
                let side = if n == 9 { 3 } else { 4 };
                let at = self.slots[u.slot + i].v[0] as usize;
                let mut m = [0.0; 16];
                for r in 0..side {
                    m[r * 4..r * 4 + side].copy_from_slice(&chunk[r * side..(r + 1) * side]);
                }
                self.mats[at] = m;
            } else {
                let mut v = Value::zero(u.kind);
                v.v[..n].copy_from_slice(chunk);
                self.slots[u.slot + i] = v;
            }
        }
        Ok(())
    }

    fn send_image(&mut self, name: &str, image: &Image) {
        let Some(slot) = self.uniforms.get(name).filter(|u| u.kind.k == Kind::Sampler).map(|u| u.slot) else { return };
        let current = self.slots[slot].v[0] as usize;
        if current > 0 {
            self.textures[current - 1] = Rc::new(image.clone());
        } else {
            self.textures.push(Rc::new(image.clone()));
            self.slots[slot].v[0] = self.textures.len() as f32;
        }
    }

    fn set(&mut self, name: &str, v: [f32; 4]) {
        let s = self.builtins[name];
        self.slots[s].v = v;
    }

    fn set_matrix(&mut self, name: &str, m: [f32; 16]) {
        let at = self.slots[self.builtins[name]].v[0] as usize;
        self.mats[at] = m;
    }

    /// Começa uma execução: descarta temporários e roda as variáveis globais.
    fn begin<'a>(&'a mut self, main: Option<&'a Image>, steps: &'a mut u32) -> (Machine<'a>, &'a Function) {
        self.mats.truncate(self.fixed);
        let mut machine =
            Machine { functions: &self.functions, slots: &mut self.slots, mats: &mut self.mats, textures: &self.textures, main, steps };
        for g in &self.globals {
            machine.exec(g);
        }
        (machine, &self.functions[self.entry])
    }
}

pub const IDENTITY: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// Modo GPU: o código vai inteiro para o WebGL; aqui só se anotam os uniforms.
pub struct Native {
    pub vertex: String,
    pub pixel: String,
    /// nome -> (tipo do comando de uniform, componentes); tipo 0 = imagem
    pub uniforms: HashMap<String, (u8, u8)>,
}

fn has_entry(tokens: &[(Token, u32)], name: &str) -> bool {
    tokens.windows(3).any(|w| {
        matches!(&w[0].0, Token::Name(t) if t == "vec4") && matches!(&w[1].0, Token::Name(n) if n == name) && w[2].0 == Token::Op("(")
    })
}

impl Native {
    pub fn new(sources: &[&str]) -> Result<Native, String> {
        let mut out = Native { vertex: String::new(), pixel: String::new(), uniforms: HashMap::new() };
        for source in sources {
            for (stage, entry) in [("VERTEX", "position"), ("PIXEL", "effect")] {
                let tokens = tokenize(source, stage)?;
                let slot = if stage == "VERTEX" { &mut out.vertex } else { &mut out.pixel };
                if !slot.is_empty() || !has_entry(&tokens, entry) {
                    continue;
                }
                *slot = source.to_string();
                let mut it = tokens.iter().map(|t| &t.0).peekable();
                while let Some(t) = it.next() {
                    if !matches!(t, Token::Name(n) if n == "extern" || n == "uniform") {
                        continue;
                    }
                    let mut type_ = None;
                    for t in it.by_ref() {
                        let Token::Name(n) = t else { break };
                        if !matches!(n.as_str(), "highp" | "mediump" | "lowp") {
                            type_ = type_name(n);
                            break;
                        }
                    }
                    let Some(t) = type_ else { continue };
                    let code = match t.k {
                        Kind::F => (1, t.n),
                        Kind::I | Kind::B => (2, t.n),
                        Kind::Mat2 => (3, 2),
                        Kind::Mat3 => (3, 3),
                        Kind::Mat4 => (3, 4),
                        Kind::Sampler => (0, 1),
                    };
                    let mut depth = 0;
                    let mut expect = true;
                    for t in it.by_ref() {
                        match t {
                            Token::Name(n) if expect && depth == 0 => {
                                out.uniforms.insert(n.clone(), code);
                                expect = false;
                            }
                            Token::Op("[") => depth += 1,
                            Token::Op("]") => depth -= 1,
                            Token::Op(",") => expect = true,
                            Token::Op(";") => break,
                            _ => {}
                        }
                    }
                }
            }
        }
        if out.vertex.is_empty() && out.pixel.is_empty() {
            return Err("o shader precisa de uma função effect (pixel) ou position (vértice)".into());
        }
        Ok(out)
    }
}

pub struct Shader {
    pub native: Option<Native>,
    vertex: Option<Program>,
    pixel: Option<Program>,
    steps: u32,
    /// Trabalho total do quadro, para não travar a IDE.
    pub spent: u64,
}

/// Saída do shader de vértice. `varyings` começa com VaryingTexCoord e VaryingColor,
/// seguidos dos varyings do pixel shader, 4 números cada.
pub struct Vertex {
    pub position: [f32; 4],
    pub varyings: Vec<f32>,
}

impl Shader {
    pub fn compile(sources: &[&str], gpu: bool) -> Result<Shader, String> {
        if sources.iter().any(|s| s.len() > 100_000) {
            return Err("shader grande demais".into());
        }
        if gpu {
            let native = Some(Native::new(sources)?);
            return Ok(Shader { native, vertex: None, pixel: None, steps: 0, spent: 0 });
        }
        let (mut vertex, mut pixel) = (None, None);
        for source in sources {
            if vertex.is_none() {
                vertex = Program::compile(source, "VERTEX", "position", 2)?;
            }
            if pixel.is_none() {
                pixel = Program::compile(source, "PIXEL", "effect", 4)?;
            }
        }
        if vertex.is_none() && pixel.is_none() {
            return Err("o shader precisa de 'vec4 effect(vec4 color, Image tex, vec2 tc, vec2 sc)' ou \
                        'vec4 position(mat4 transform_projection, vec4 vertex_position)'"
                .into());
        }
        Ok(Shader { native: None, vertex, pixel, steps: 0, spent: 0 })
    }

    pub fn has_vertex(&self) -> bool {
        self.vertex.is_some() || self.native.as_ref().is_some_and(|n| !n.vertex.is_empty())
    }
    pub fn has_pixel(&self) -> bool {
        self.pixel.is_some()
    }
    fn programs(&mut self) -> impl Iterator<Item = &mut Program> {
        self.vertex.iter_mut().chain(self.pixel.iter_mut())
    }
    fn uniform(&self, name: &str) -> Option<Type> {
        self.vertex.iter().chain(self.pixel.iter()).find_map(|p| p.uniforms.get(name).map(|u| u.kind))
    }
    pub fn has_uniform(&self, name: &str) -> bool {
        self.uniform(name).is_some() || self.native.as_ref().is_some_and(|n| n.uniforms.contains_key(name))
    }

    /// Números em sequência: vetores, matrizes e arrays vêm achatados.
    pub fn send(&mut self, name: &str, data: &[f32]) -> Result<(), String> {
        if !self.has_uniform(name) {
            return Err(format!("o shader não tem o uniform '{name}'"));
        }
        self.programs().try_for_each(|p| p.send(name, data))
    }

    pub fn send_image(&mut self, name: &str, image: Image) -> Result<(), String> {
        if self.uniform(name).map(|t| t.k) != Some(Kind::Sampler) {
            return Err(format!("o shader não tem a imagem '{name}'"));
        }
        self.programs().for_each(|p| p.send_image(name, &image));
        Ok(())
    }

    pub fn set_screen(&mut self, w: u32, h: u32) {
        self.programs().for_each(|p| p.set("love_ScreenSize", [w as f32, h as f32, 0.0, 0.0]));
    }

    /// Matrizes do desenho atual (por linhas).
    pub fn set_transform(&mut self, projection: [f32; 16], transform: [f32; 16], both: [f32; 16]) {
        self.programs().for_each(|p| {
            p.set_matrix("ProjectionMatrix", projection);
            p.set_matrix("TransformMatrix", transform);
            p.set_matrix("TransformProjectionMatrix", both);
        });
    }

    /// Roda o shader de vértice. `attributes`: (nome, valores) do vértice.
    pub fn vertex<'a>(&mut self, attributes: impl Iterator<Item = (&'a str, &'a [f32])>, constant: [f32; 4]) -> Option<Vertex> {
        let program = self.vertex.as_mut()?;
        let (mut position, mut coord, mut color) = ([0.0, 0.0, 0.0, 1.0], [0.0; 4], [1.0; 4]);
        let mut custom = Vec::new();
        for (name, values) in attributes {
            let into = match name {
                "VertexPosition" => &mut position,
                "VertexTexCoord" => &mut coord,
                "VertexColor" => &mut color,
                _ => {
                    custom.push((name, values));
                    continue;
                }
            };
            for (a, b) in into.iter_mut().zip(values) {
                *a = *b;
            }
        }
        program.set("VertexPosition", position);
        program.set("VertexTexCoord", coord);
        program.set("VertexColor", color);
        program.set("ConstantColor", constant);
        program.set("VaryingTexCoord", coord);
        program.set("VaryingColor", [0, 1, 2, 3].map(|i| color[i] * constant[i]));
        for (name, slot, t) in &program.attributes {
            let mut v = [0.0; 4];
            if let Some((_, values)) = custom.iter().find(|c| c.0 == name) {
                for (a, b) in v.iter_mut().zip(*values) {
                    *a = *b;
                }
            }
            program.slots[*slot] = Value { k: t.k, n: t.n, v };
        }
        self.steps = 0;
        let screen_matrix = program.slots[program.builtins["TransformProjectionMatrix"]];
        let (mut machine, f) = program.begin(None, &mut self.steps);
        for ((slot, t, _), v) in f.params.iter().zip([screen_matrix, Value::vec(4, position)]) {
            machine.slots[*slot] = convert(*t, v);
        }
        let out = match machine.exec(&f.body) {
            Flow::Return(v) => v,
            _ => Value::vec(4, [0.0; 4]),
        };
        let mut varyings = Vec::new();
        for name in ["VaryingTexCoord", "VaryingColor"] {
            varyings.extend(program.slots[program.builtins[name]].v);
        }
        if let Some(pixel) = &self.pixel {
            for (name, _, _) in &pixel.varyings {
                let v = program.varyings.iter().find(|v| &v.0 == name).map_or([0.0; 4], |v| program.slots[v.1].v);
                varyings.extend(v);
            }
        }
        self.spent += self.steps as u64;
        Some(Vertex { position: [0, 1, 2, 3].map(|i| out.at(i)), varyings })
    }

    /// Entrega ao pixel shader os varyings interpolados.
    pub fn set_varyings(&mut self, values: &[f32]) {
        if let Some(p) = &mut self.pixel {
            for ((_, slot, t), v) in p.varyings.iter().zip(values.chunks_exact(4)) {
                p.slots[*slot] = Value { k: t.k, n: t.n, v: [v[0], v[1], v[2], v[3]] };
            }
        }
    }

    /// Cor de um pixel; None = discard. `texture` é a imagem sendo desenhada.
    pub fn run(&mut self, color: [u8; 4], texture: Option<&Image>, tc: (f32, f32), sc: (f32, f32)) -> Option<[u8; 4]> {
        let Some(program) = self.pixel.as_mut() else { return Some(color) };
        // limite por quadro: um shader pesado numa tela grande não pode travar tudo
        if self.spent > 40_000_000 {
            return Some(color);
        }
        self.steps = 0;
        let base = color.map(|c| c as f32 / 255.0);
        program.set("love_PixelCoord", [sc.0, sc.1, 0.0, 0.0]);
        program.set("VaryingColor", base);
        program.set("VaryingTexCoord", [tc.0, tc.1, 0.0, 0.0]);
        let (mut machine, f) = program.begin(texture, &mut self.steps);
        let args = [
            Value::vec(4, base),
            Value { k: Kind::Sampler, n: 1, v: [0.0; 4] },
            Value::vec(2, [tc.0, tc.1, 0.0, 0.0]),
            Value::vec(2, [sc.0, sc.1, 0.0, 0.0]),
        ];
        for ((slot, t, _), v) in f.params.iter().zip(args) {
            machine.slots[*slot] = convert(*t, v);
        }
        let result = match machine.exec(&f.body) {
            Flow::Discard => None,
            Flow::Return(v) => Some(v),
            _ => Some(Value::vec(4, [0.0; 4])),
        };
        self.spent += self.steps as u64 + 1;
        result.map(|v| [0, 1, 2, 3].map(|i| (v.at(i).clamp(0.0, 1.0) * 255.0 + 0.5) as u8))
    }
}

// ---------------------------------------------------------------- execução
enum Flow {
    Normal,
    Break,
    Continue,
    Return(Value),
    Discard,
}

struct Machine<'a> {
    functions: &'a [Function],
    slots: &'a mut Vec<Value>,
    mats: &'a mut Vec<[f32; 16]>,
    textures: &'a [Rc<Image>],
    main: Option<&'a Image>,
    steps: &'a mut u32,
}

const BUDGET: u32 = 20_000;

fn map(a: Value, f: impl Fn(f32) -> f32) -> Value {
    Value { k: Kind::F, n: a.n, v: a.v.map(f) }
}
fn zip(a: Value, b: Value, f: impl Fn(f32, f32) -> f32) -> Value {
    let n = a.n.max(b.n);
    let mut v = [0.0; 4];
    for (i, out) in v.iter_mut().enumerate().take(n as usize) {
        *out = f(a.at(i), b.at(i));
    }
    let k = if a.k == Kind::I && b.k == Kind::I { Kind::I } else { Kind::F };
    Value { k, n, v }
}
fn dot(a: Value, b: Value) -> f32 {
    (0..a.n.max(b.n) as usize).map(|i| a.at(i) * b.at(i)).sum()
}

fn binary(op: &str, a: Value, b: Value) -> Value {
    match op {
        "+" => zip(a, b, |x, y| x + y),
        "-" => zip(a, b, |x, y| x - y),
        "*" if a.k == Kind::Mat2 || b.k == Kind::Mat2 => {
            let m = |m: &Value, v: &Value, row: bool| {
                let c = |i: usize, j: usize| m.v[i * 2 + j];
                if row {
                    Value::vec(2, [v.v[0] * c(0, 0) + v.v[1] * c(0, 1), v.v[0] * c(1, 0) + v.v[1] * c(1, 1), 0.0, 0.0])
                } else {
                    Value::vec(2, [c(0, 0) * v.v[0] + c(1, 0) * v.v[1], c(0, 1) * v.v[0] + c(1, 1) * v.v[1], 0.0, 0.0])
                }
            };
            match (a.k == Kind::Mat2, b.k == Kind::Mat2) {
                (true, true) => {
                    let col = |j: usize| m(&a, &Value::vec(2, [b.v[j * 2], b.v[j * 2 + 1], 0.0, 0.0]), false);
                    let (x, y) = (col(0), col(1));
                    Value { k: Kind::Mat2, n: 4, v: [x.v[0], x.v[1], y.v[0], y.v[1]] }
                }
                (true, false) if b.n == 2 => m(&a, &b, false),
                (false, true) if a.n == 2 => m(&b, &a, true),
                (true, false) => Value { k: Kind::Mat2, ..zip(a, b, |x, y| x * y) },
                _ => Value { k: Kind::Mat2, ..zip(a, b, |x, y| x * y) },
            }
        }
        "*" => zip(a, b, |x, y| x * y),
        "/" => {
            let int = a.k == Kind::I && b.k == Kind::I;
            zip(a, b, |x, y| if int { if y == 0.0 { 0.0 } else { (x / y).trunc() } } else { x / y })
        }
        "%" => zip(a, b, |x, y| if y == 0.0 { 0.0 } else { x % y }),
        "==" => Value::b((0..a.n.max(b.n) as usize).all(|i| a.at(i) == b.at(i))),
        "!=" => Value::b((0..a.n.max(b.n) as usize).any(|i| a.at(i) != b.at(i))),
        "<" => Value::b(a.v[0] < b.v[0]),
        ">" => Value::b(a.v[0] > b.v[0]),
        "<=" => Value::b(a.v[0] <= b.v[0]),
        ">=" => Value::b(a.v[0] >= b.v[0]),
        "^^" => Value::b(a.truth() != b.truth()),
        "&" => Value::i((a.v[0] as i32 & b.v[0] as i32) as f32),
        "|" => Value::i((a.v[0] as i32 | b.v[0] as i32) as f32),
        "^" => Value::i((a.v[0] as i32 ^ b.v[0] as i32) as f32),
        "<<" => Value::i((a.v[0] as i32).wrapping_shl(b.v[0] as u32) as f32),
        ">>" => Value::i((a.v[0] as i32).wrapping_shr(b.v[0] as u32) as f32),
        _ => a,
    }
}

impl Machine<'_> {
    fn index(&mut self, e: &Expr, len: usize) -> usize {
        (self.eval(e).v[0].max(0.0) as usize).min(len.saturating_sub(1))
    }

    fn matrix(&mut self, kind: Kind, m: [f32; 16]) -> Value {
        // um laço criando matrizes sem parar não pode gastar a memória toda
        if self.mats.len() < 4096 {
            self.mats.push(m);
        }
        Value { k: kind, n: 1, v: [(self.mats.len() - 1) as f32, 0.0, 0.0, 0.0] }
    }
    fn mat(&self, v: Value) -> [f32; 16] {
        self.mats.get(v.v[0] as usize).copied().unwrap_or([0.0; 16])
    }

    /// Operação entre dois valores, com as regras de álgebra para mat3 e mat4.
    fn op(&mut self, op: &str, a: Value, b: Value) -> Value {
        let is_mat = |v: &Value| matches!(v.k, Kind::Mat3 | Kind::Mat4);
        if !is_mat(&a) && !is_mat(&b) {
            return binary(op, a, b);
        }
        let kind = if is_mat(&a) { a.k } else { b.k };
        let side = if kind == Kind::Mat3 { 3 } else { 4 };
        if is_mat(&a) && is_mat(&b) {
            let (x, y) = (self.mat(a), self.mat(b));
            return match op {
                "==" => Value::b(x == y),
                "!=" => Value::b(x != y),
                "*" => {
                    let mut out = [0.0; 16];
                    for r in 0..side {
                        for c in 0..side {
                            out[r * 4 + c] = (0..side).map(|k| x[r * 4 + k] * y[k * 4 + c]).sum();
                        }
                    }
                    self.matrix(kind, out)
                }
                _ => {
                    let mut out = [0.0; 16];
                    for i in 0..16 {
                        out[i] = binary(op, Value::f(x[i]), Value::f(y[i])).v[0];
                    }
                    self.matrix(kind, out)
                }
            };
        }
        let (m, other, left) = if is_mat(&a) { (self.mat(a), b, true) } else { (self.mat(b), a, false) };
        if other.n == 1 {
            let mut out = [0.0; 16];
            for r in 0..side {
                for c in 0..side {
                    let (x, y) = (Value::f(m[r * 4 + c]), Value::f(other.v[0]));
                    out[r * 4 + c] = if left { binary(op, x, y) } else { binary(op, y, x) }.v[0];
                }
            }
            return self.matrix(kind, out);
        }
        let mut out = [0.0; 4];
        for (i, value) in out.iter_mut().enumerate().take(side) {
            *value = (0..side).map(|k| other.at(k) * if left { m[i * 4 + k] } else { m[k * 4 + i] }).sum();
        }
        Value::vec(side as u8, out)
    }

    fn construct_matrix(&mut self, kind: Kind, args: &[Expr]) -> Value {
        let side = if kind == Kind::Mat3 { 3 } else { 4 };
        let mut m = [0.0; 16];
        let mut at = 0;
        for a in args {
            let v = self.eval(a);
            if args.len() == 1 && matches!(v.k, Kind::Mat3 | Kind::Mat4) {
                let source = self.mat(v);
                let small = if v.k == Kind::Mat3 { 3 } else { 4 };
                for r in 0..side {
                    for c in 0..side {
                        m[r * 4 + c] = if r < small && c < small { source[r * 4 + c] } else { (r == c) as u8 as f32 };
                    }
                }
                return self.matrix(kind, m);
            }
            if args.len() == 1 && v.n == 1 {
                for i in 0..side {
                    m[i * 5] = v.v[0];
                }
                return self.matrix(kind, m);
            }
            // o construtor do GLSL preenche coluna por coluna
            for i in 0..v.n as usize {
                if at < side * side {
                    m[(at % side) * 4 + at / side] = v.v[i];
                    at += 1;
                }
            }
        }
        self.matrix(kind, m)
    }

    fn store(&mut self, target: &LValue, op: Option<&str>, value: Value) -> Value {
        let slot = match &target.element {
            Some((i, len)) => target.slot + self.index(i, *len),
            None => target.slot,
        };
        let old = self.slots[slot];
        let picked: Option<Vec<usize>> = match (&target.swizzle, &target.component) {
            (Some(s), _) => Some(s.clone()),
            (None, Some(i)) => Some(vec![self.index(i, old.n as usize)]),
            _ => None,
        };
        match picked {
            None => {
                let v = match op {
                    Some(op) => self.op(op, old, value),
                    None => value,
                };
                let v = convert(Type { k: old.k, n: old.n }, v);
                self.slots[slot] = v;
                v
            }
            Some(parts) => {
                let mut current = Value { k: old.k, n: parts.len() as u8, v: [0.0; 4] };
                for (i, &p) in parts.iter().enumerate() {
                    current.v[i] = old.v[p];
                }
                let v = match op {
                    Some(op) => binary(op, current, value),
                    None => value,
                };
                for (i, &p) in parts.iter().enumerate() {
                    self.slots[slot].v[p] = if old.k == Kind::I { v.at(i).trunc() } else { v.at(i) };
                }
                v
            }
        }
    }

    fn sample(&self, sampler: Value, uv: Value) -> Value {
        let index = sampler.v[0] as usize;
        let image = if index == 0 { self.main } else { self.textures.get(index - 1).map(|t| &**t) };
        let Some(img) = image else { return Value::vec(4, [1.0; 4]) };
        let x = (uv.v[0] * img.w as f32).floor().clamp(0.0, img.w as f32 - 1.0);
        let y = (uv.v[1] * img.h as f32).floor().clamp(0.0, img.h as f32 - 1.0);
        Value::vec(4, img.get(x as u32, y as u32).map(|c| c as f32 / 255.0))
    }

    fn eval(&mut self, e: &Expr) -> Value {
        match e {
            Expr::Const(v) => *v,
            Expr::Load(s) => self.slots[*s],
            Expr::Element(s, len, i) => {
                let i = self.index(i, *len);
                self.slots[*s + i]
            }
            Expr::Swizzle(e, parts) => {
                let v = self.eval(e);
                let mut out = Value { k: v.k, n: parts.len() as u8, v: [0.0; 4] };
                for (i, &p) in parts.iter().enumerate() {
                    out.v[i] = v.at(p);
                }
                out
            }
            Expr::Index(e, i) => {
                let v = self.eval(e);
                if matches!(v.k, Kind::Mat3 | Kind::Mat4) {
                    // m[i] é a coluna i
                    let side = if v.k == Kind::Mat3 { 3 } else { 4 };
                    let i = self.index(i, side);
                    let m = self.mat(v);
                    let mut out = [0.0; 4];
                    for (r, value) in out.iter_mut().enumerate().take(side) {
                        *value = m[r * 4 + i];
                    }
                    Value::vec(side as u8, out)
                } else if v.k == Kind::Mat2 {
                    let i = self.index(i, 2);
                    Value::vec(2, [v.v[i * 2], v.v[i * 2 + 1], 0.0, 0.0])
                } else {
                    let i = self.index(i, v.n as usize);
                    Value { k: v.k, n: 1, v: [v.v[i], 0.0, 0.0, 0.0] }
                }
            }
            Expr::Neg(e) => {
                let v = self.eval(e);
                Value { v: v.v.map(|x| -x), ..v }
            }
            Expr::Not(e) => Value::b(!self.eval(e).truth()),
            Expr::Binary("&&", a, b) => Value::b(self.eval(a).truth() && self.eval(b).truth()),
            Expr::Binary("||", a, b) => Value::b(self.eval(a).truth() || self.eval(b).truth()),
            Expr::Binary(op, a, b) => {
                let (a, b) = (self.eval(a), self.eval(b));
                self.op(op, a, b)
            }
            Expr::Ternary(c, a, b) => {
                if self.eval(c).truth() {
                    self.eval(a)
                } else {
                    self.eval(b)
                }
            }
            Expr::Comma(a, b) => {
                self.eval(a);
                self.eval(b)
            }
            Expr::Assign(target, op, value) => {
                let v = self.eval(value);
                self.store(target, *op, v)
            }
            Expr::Step(target, delta, prefix) => {
                let new = self.store(target, Some("+"), Value::i(*delta));
                if *prefix {
                    new
                } else {
                    binary("-", new, Value::i(*delta))
                }
            }
            Expr::Construct(t, args) => {
                if matches!(t.k, Kind::Mat3 | Kind::Mat4) {
                    return self.construct_matrix(t.k, args);
                }
                if args.len() == 1 {
                    let v = self.eval(&args[0]);
                    if t.k == Kind::Mat2 && v.n == 1 {
                        return Value { k: Kind::Mat2, n: 4, v: [v.v[0], 0.0, 0.0, v.v[0]] };
                    }
                    let mut out = convert(*t, v);
                    if t.k == Kind::B {
                        out.v = out.v.map(|x| (x != 0.0) as u8 as f32);
                    }
                    return out;
                }
                let mut out = Value::zero(*t);
                let mut at = 0;
                for a in args {
                    let v = self.eval(a);
                    for i in 0..v.n as usize {
                        if at < t.n as usize {
                            out.v[at] = if t.k == Kind::I { v.v[i].trunc() } else { v.v[i] };
                            at += 1;
                        }
                    }
                }
                out
            }
            Expr::Builtin(b, args) => {
                let mut v = [Value::f(0.0); 3];
                for (i, a) in args.iter().enumerate() {
                    v[i] = self.eval(a);
                }
                self.builtin(*b, v, args.len())
            }
            Expr::Call(f, args, outs) => {
                let function = &self.functions[*f];
                // todos os argumentos são avaliados antes de escrever nos parâmetros
                let values: Vec<Value> = args.iter().map(|a| self.eval(a)).collect();
                for ((slot, t, _), v) in function.params.iter().zip(values) {
                    self.slots[*slot] = convert(*t, v);
                }
                *self.steps += 1;
                let result = match self.exec(&function.body) {
                    Flow::Return(v) => convert(function.ret, v),
                    _ => Value::zero(function.ret),
                };
                for (param, target) in outs {
                    let v = self.slots[*param];
                    self.store(target, None, v);
                }
                result
            }
        }
    }

    fn builtin(&mut self, b: Builtin, [a, y, z]: [Value; 3], count: usize) -> Value {
        use Builtin::*;
        let compare = |f: fn(f32, f32) -> bool| Value { k: Kind::B, ..zip(a, y, |p, q| f(p, q) as u8 as f32) };
        match b {
            Abs => map(a, f32::abs),
            Sign => map(a, |x| if x > 0.0 { 1.0 } else if x < 0.0 { -1.0 } else { 0.0 }),
            Floor => map(a, f32::floor),
            Ceil => map(a, f32::ceil),
            Round => map(a, f32::round),
            Trunc => map(a, f32::trunc),
            Fract => map(a, |x| x - x.floor()),
            Mod => zip(a, y, |x, m| x - m * (x / m).floor()),
            Min => zip(a, y, f32::min),
            Max => zip(a, y, f32::max),
            Clamp => zip(zip(a, y, f32::max), z, f32::min),
            Mix => {
                let d = zip(y, a, |p, q| p - q);
                zip(a, zip(d, z, |d, t| d * t), |x, d| x + d)
            }
            Step => zip(a, y, |edge, x| (x >= edge) as u8 as f32),
            Smoothstep => {
                let t = zip(zip(z, a, |x, e| x - e), zip(y, a, |e1, e0| e1 - e0), |n, d| (n / d).clamp(0.0, 1.0));
                map(t, |t| t * t * (3.0 - 2.0 * t))
            }
            Sqrt => map(a, f32::sqrt),
            Inversesqrt => map(a, |x| 1.0 / x.sqrt()),
            Pow => zip(a, y, f32::powf),
            Exp => map(a, f32::exp),
            Log => map(a, f32::ln),
            Exp2 => map(a, f32::exp2),
            Log2 => map(a, f32::log2),
            Sin => map(a, f32::sin),
            Cos => map(a, f32::cos),
            Tan => map(a, f32::tan),
            Asin => map(a, f32::asin),
            Acos => map(a, f32::acos),
            Atan if count == 2 => zip(a, y, f32::atan2),
            Atan => map(a, f32::atan),
            Radians => map(a, f32::to_radians),
            Degrees => map(a, f32::to_degrees),
            Length => Value::f(dot(a, a).sqrt()),
            Distance => {
                let d = zip(a, y, |p, q| p - q);
                Value::f(dot(d, d).sqrt())
            }
            Dot => Value::f(dot(a, y)),
            Cross => Value::vec(3, [a.v[1] * y.v[2] - a.v[2] * y.v[1], a.v[2] * y.v[0] - a.v[0] * y.v[2], a.v[0] * y.v[1] - a.v[1] * y.v[0], 0.0]),
            Normalize => {
                let l = dot(a, a).sqrt();
                map(a, |x| if l > 0.0 { x / l } else { 0.0 })
            }
            Reflect => {
                let d = 2.0 * dot(y, a);
                zip(a, y, |i, n| i - d * n)
            }
            Transpose if matches!(a.k, Kind::Mat3 | Kind::Mat4) => {
                let m = self.mat(a);
                let mut out = [0.0; 16];
                for r in 0..4 {
                    for c in 0..4 {
                        out[r * 4 + c] = m[c * 4 + r];
                    }
                }
                self.matrix(a.k, out)
            }
            Transpose => Value { v: [a.v[0], a.v[2], a.v[1], a.v[3]], ..a },
            Texel => self.sample(a, y),
            Any => Value::b((0..a.n as usize).any(|i| a.v[i] != 0.0)),
            All => Value::b((0..a.n as usize).all(|i| a.v[i] != 0.0)),
            Not => Value { k: Kind::B, ..map(a, |x| (x == 0.0) as u8 as f32) },
            LessThan => compare(|p, q| p < q),
            LessThanEqual => compare(|p, q| p <= q),
            GreaterThan => compare(|p, q| p > q),
            GreaterThanEqual => compare(|p, q| p >= q),
            Equal => compare(|p, q| p == q),
            NotEqual => compare(|p, q| p != q),
        }
    }

    fn exec(&mut self, s: &Stmt) -> Flow {
        match s {
            Stmt::Expr(e) => {
                self.eval(e);
            }
            Stmt::Decl(slot, init, t) => {
                let v = match init {
                    Some(e) => convert(*t, self.eval(e)),
                    None => Value::zero(*t),
                };
                self.slots[*slot] = v;
            }
            Stmt::Array(slot, len, items, t) => {
                for i in 0..*len {
                    self.slots[slot + i] = match items.get(i) {
                        Some(e) => convert(*t, self.eval(e)),
                        None => Value::zero(*t),
                    };
                }
            }
            Stmt::If(c, a, b) => {
                if self.eval(c).truth() {
                    return self.exec(a);
                } else if let Some(b) = b {
                    return self.exec(b);
                }
            }
            Stmt::Loop { init, cond, step, body, check_first } => {
                if let Some(init) = init {
                    self.exec(init);
                }
                let mut first = !check_first;
                loop {
                    *self.steps += 1;
                    if *self.steps > BUDGET {
                        break;
                    }
                    if !first {
                        if let Some(c) = cond {
                            if !self.eval(c).truth() {
                                break;
                            }
                        }
                    }
                    first = false;
                    match self.exec(body) {
                        Flow::Break => break,
                        f @ (Flow::Return(_) | Flow::Discard) => return f,
                        _ => {}
                    }
                    if let Some(step) = step {
                        self.eval(step);
                    }
                }
            }
            Stmt::Return(e) => return Flow::Return(e.as_ref().map_or(Value::f(0.0), |e| self.eval(e))),
            Stmt::Break => return Flow::Break,
            Stmt::Continue => return Flow::Continue,
            Stmt::Discard => return Flow::Discard,
            Stmt::Block(list) => {
                for s in list {
                    match self.exec(s) {
                        Flow::Normal => {}
                        f => return f,
                    }
                }
            }
        }
        Flow::Normal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(body: &str) -> [u8; 4] {
        let src = format!("{body}");
        Shader::compile(&[&src], false).unwrap_or_else(|e| panic!("{e}")).run([255; 4], None, (0.5, 0.5), (10.0, 20.0)).unwrap()
    }

    #[test]
    fn linguagem() {
        let c = run("
            #define TWO 2.0
            const float K = 0.25;
            float soma(float a, out float dobro) { dobro = a * TWO; return a + K; }
            vec4 effect(vec4 color, Image tex, vec2 tc, vec2 sc) {
                float d; float s = soma(0.25, d);
                float w[3] = float[](0.1, 0.2, 0.3);
                float t = 0.0;
                for (int i = 0; i < 3; i++) { if (i == 1) continue; t += w[i]; }
                vec4 r = vec4(0.0);
                r.rg = vec2(s, d);
                r.b = t; r.a = 1;
                mat2 m = mat2(0.0, 1.0, -1.0, 0.0);
                vec2 v = m * vec2(1.0, 0.0);
                if (v.y != 1.0 || 7 / 2 != 3 || distance(sc, vec2(10.0, 20.0)) > 0.1) discard;
                return r * color;
            }");
        assert_eq!(c, [128, 128, 102, 255]);
    }

    #[test]
    fn erros_e_limites() {
        for bad in [
            "x",
            "vec4 effect(vec4 c, Image t, vec2 a, vec2 b) { return nada; }",
            "extern float t; vec4 effect(vec4 c, Image i, vec2 a, vec2 b) { t = 1.0; return c; }",
            "vec4 effect(vec4 c, Image t, vec2 a, vec2 b) { return inverse(c); }",
            "float f(float x) { return f(x); }",
        ] {
            assert!(Shader::compile(&[bad], false).is_err(), "{bad}");
        }
        let deep = format!("vec4 effect(vec4 c, Image t, vec2 a, vec2 b) {{ return {}c{}; }}", "(".repeat(5000), ")".repeat(5000));
        assert!(Shader::compile(&[&deep], false).is_err());
        run("vec4 effect(vec4 c, Image t, vec2 a, vec2 b) { while (true) {} return c; }");
    }
}
