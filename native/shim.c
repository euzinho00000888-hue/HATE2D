/* Limite de instruções: impede que um "while true do end" trave a IDE.
   Fica em C para o longjmp do lua_error nunca atravessar código Rust. */
#include "lua.h"
#include "lauxlib.h"
#include "lualib.h"

/* um lua_State por thread do sistema */
static _Thread_local int ticks = 0;
static _Thread_local const volatile unsigned char *cancel = 0;

void hate_cancel_flag(const unsigned char *flag) { cancel = flag; }

static void cancel_hook(lua_State *L, lua_Debug *ar) {
  (void)ar;
  if (cancel && *cancel)
    luaL_error(L, "thread encerrada");
}

static void hook(lua_State *L, lua_Debug *ar) {
  (void)ar;
  if (++ticks > 300)
    luaL_error(L, "o script demorou demais (loop infinito?)");
}

void hate_arm(lua_State *L) {
  if (cancel) { /* threads podem rodar para sempre, até o jogo parar */
    lua_sethook(L, cancel_hook, LUA_MASKCOUNT, 10000);
    return;
  }
  ticks = 0;
  lua_sethook(L, hook, LUA_MASKCOUNT, 1000000);
}

/* Só bibliotecas seguras: sem io ou package; de `os` o prelude deixa só o relógio. */
void hate_openlibs(lua_State *L) {
  static const luaL_Reg libs[] = {
    {"_G", luaopen_base}, {"table", luaopen_table}, {"string", luaopen_string},
    {"math", luaopen_math}, {"coroutine", luaopen_coroutine}, {"utf8", luaopen_utf8},
    {LUA_OSLIBNAME, luaopen_os},
    {NULL, NULL}};
  for (const luaL_Reg *l = libs; l->func; l++) {
    luaL_requiref(L, l->name, l->func, 1);
    lua_pop(L, 1);
  }
}
