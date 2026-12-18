/* love.physics sobre o Box2D 3. Aqui ficam só primitivas; a API em si está em src/physics.lua.
   Todas as medidas chegam em metros. Ids do Box2D viajam como inteiros do Lua. */
#include <string.h>
#include <math.h>
#include <stdint.h>
#include "box2d/box2d.h"
#include "lauxlib.h"
#include "lua.h"

static float F(lua_State *L, int i) {
  double v = luaL_checknumber(L, i);
  if (!isfinite(v) || fabs(v) > 1e7) luaL_error(L, "love.physics: número inválido");
  return (float)v;
}
static b2Vec2 V(lua_State *L, int i) { b2Vec2 v = {F(L, i), F(L, i + 1)}; return v; }
static b2WorldId W(lua_State *L, int i) {
  b2WorldId w = b2LoadWorldId((uint32_t)luaL_checkinteger(L, i));
  if (!b2World_IsValid(w)) luaL_error(L, "love.physics: o World já foi destruído");
  return w;
}
static b2BodyId B(lua_State *L, int i) {
  b2BodyId b = b2LoadBodyId((uint64_t)luaL_checkinteger(L, i));
  if (!b2Body_IsValid(b)) luaL_error(L, "love.physics: o Body já foi destruído");
  return b;
}
static b2ShapeId S(lua_State *L, int i) {
  b2ShapeId s = b2LoadShapeId((uint64_t)luaL_checkinteger(L, i));
  if (!b2Shape_IsValid(s)) luaL_error(L, "love.physics: a Fixture já foi destruída");
  return s;
}
static void push_shape(lua_State *L, b2ShapeId s) { lua_pushinteger(L, (lua_Integer)b2StoreShapeId(s)); }
static int push_vec(lua_State *L, b2Vec2 v) { lua_pushnumber(L, v.x); lua_pushnumber(L, v.y); return 2; }

static int world_new(lua_State *L) {
  b2WorldDef d = b2DefaultWorldDef();
  d.gravity = V(L, 1);
  d.enableSleep = lua_toboolean(L, 3);
  b2WorldId w = b2CreateWorld(&d);
  if (!b2World_IsValid(w)) return luaL_error(L, "love.physics: mundos demais");
  lua_pushinteger(L, b2StoreWorldId(w));
  return 1;
}
static int world_destroy(lua_State *L) { b2DestroyWorld(W(L, 1)); return 0; }
static int world_gravity(lua_State *L) { b2World_SetGravity(W(L, 1), V(L, 2)); return 0; }

static void pair(lua_State *L, int list, int *n, b2ShapeId a, b2ShapeId b, b2Vec2 normal) {
  if (!b2Shape_IsValid(a) || !b2Shape_IsValid(b)) return;
  lua_createtable(L, 4, 0);
  push_shape(L, a); lua_rawseti(L, -2, 1);
  push_shape(L, b); lua_rawseti(L, -2, 2);
  lua_pushnumber(L, normal.x); lua_rawseti(L, -2, 3);
  lua_pushnumber(L, normal.y); lua_rawseti(L, -2, 4);
  lua_rawseti(L, list, ++*n);
}

/* (mundo, dt) -> contatos iniciados, contatos encerrados */
static int world_step(lua_State *L) {
  b2WorldId w = W(L, 1);
  float dt = F(L, 2);
  if (dt > 0) b2World_Step(w, dt > 0.1f ? 0.1f : dt, 4);
  lua_settop(L, 0);
  lua_newtable(L);
  lua_newtable(L);
  if (dt <= 0) return 2;
  int nb = 0, ne = 0;
  b2Vec2 zero = {0, 0};
  b2ContactEvents c = b2World_GetContactEvents(w);
  for (int i = 0; i < c.beginCount; i++)
    pair(L, 1, &nb, c.beginEvents[i].shapeIdA, c.beginEvents[i].shapeIdB, c.beginEvents[i].manifold.normal);
  for (int i = 0; i < c.endCount; i++) pair(L, 2, &ne, c.endEvents[i].shapeIdA, c.endEvents[i].shapeIdB, zero);
  b2SensorEvents s = b2World_GetSensorEvents(w);
  for (int i = 0; i < s.beginCount; i++)
    pair(L, 1, &nb, s.beginEvents[i].sensorShapeId, s.beginEvents[i].visitorShapeId, zero);
  for (int i = 0; i < s.endCount; i++) pair(L, 2, &ne, s.endEvents[i].sensorShapeId, s.endEvents[i].visitorShapeId, zero);
  return 2;
}

static int body_new(lua_State *L) {
  b2BodyDef d = b2DefaultBodyDef();
  b2WorldId w = W(L, 1);
  d.position = V(L, 2);
  d.type = (b2BodyType)luaL_checkinteger(L, 4);
  if (d.type < b2_staticBody || d.type > b2_dynamicBody) return luaL_error(L, "tipo de corpo inválido");
  lua_pushinteger(L, (lua_Integer)b2StoreBodyId(b2CreateBody(w, &d)));
  return 1;
}
static int body_destroy(lua_State *L) { b2DestroyBody(B(L, 1)); return 0; }
/* -> x, y, ângulo, vx, vy, velocidade angular, massa */
static int body_get(lua_State *L) {
  b2BodyId b = B(L, 1);
  b2Vec2 p = b2Body_GetPosition(b), v = b2Body_GetLinearVelocity(b);
  push_vec(L, p);
  lua_pushnumber(L, b2Rot_GetAngle(b2Body_GetRotation(b)));
  push_vec(L, v);
  lua_pushnumber(L, b2Body_GetAngularVelocity(b));
  lua_pushnumber(L, b2Body_GetMass(b));
  return 7;
}
static int body_transform(lua_State *L) {
  b2Body_SetTransform(B(L, 1), V(L, 2), b2MakeRot(F(L, 4)));
  b2Body_SetAwake(B(L, 1), true);
  return 0;
}
static int body_velocity(lua_State *L) { b2Body_SetLinearVelocity(B(L, 1), V(L, 2)); return 0; }
/* (corpo, qual, a, b, c, d) */
static int body_set(lua_State *L) {
  b2BodyId b = B(L, 1);
  const char *what = luaL_checkstring(L, 2);
  int at = lua_gettop(L) >= 6;
  switch (what[0]) {
    case 'f': /* força */
      if (at) b2Body_ApplyForce(b, V(L, 3), V(L, 5), true);
      else b2Body_ApplyForceToCenter(b, V(L, 3), true);
      break;
    case 'i': /* impulso */
      if (at) b2Body_ApplyLinearImpulse(b, V(L, 3), V(L, 5), true);
      else b2Body_ApplyLinearImpulseToCenter(b, V(L, 3), true);
      break;
    case 't': b2Body_ApplyTorque(b, F(L, 3), true); break;
    case 'a': b2Body_ApplyAngularImpulse(b, F(L, 3), true); break;
    case 'w': b2Body_SetAngularVelocity(b, F(L, 3)); break;
    case 'g': b2Body_SetGravityScale(b, F(L, 3)); break;
    case 'r': b2Body_SetFixedRotation(b, lua_toboolean(L, 3)); break;
    case 'b': b2Body_SetBullet(b, lua_toboolean(L, 3)); break;
    case 'l': b2Body_SetLinearDamping(b, F(L, 3)); break;
    case 'd': b2Body_SetAngularDamping(b, F(L, 3)); break;
    case 'k': b2Body_SetAwake(b, lua_toboolean(L, 3)); break;
    case 'y': b2Body_SetType(b, (b2BodyType)(int)F(L, 3)); break;
    default: return luaL_error(L, "propriedade desconhecida");
  }
  return 0;
}

/* (corpo, densidade, atrito, quique, sensor, categoria, máscara, tipo, ...) */
static int shape_new(lua_State *L) {
  b2BodyId b = B(L, 1);
  b2ShapeDef d = b2DefaultShapeDef();
  d.density = fmaxf(F(L, 2), 0);
  d.material.friction = fmaxf(F(L, 3), 0);
  d.material.restitution = fmaxf(F(L, 4), 0);
  d.isSensor = lua_toboolean(L, 5);
  d.filter.categoryBits = (uint64_t)luaL_checkinteger(L, 6);
  d.filter.maskBits = (uint64_t)luaL_checkinteger(L, 7);
  d.enableContactEvents = true;
  d.enableSensorEvents = true;
  const char *kind = luaL_checkstring(L, 8);
  b2ShapeId s;
  if (kind[0] == 'c') {
    b2Circle c = {V(L, 9), F(L, 11)};
    if (!(c.radius > 0.001f)) return luaL_error(L, "raio pequeno demais");
    s = b2CreateCircleShape(b, &d, &c);
  } else if (kind[0] == 'e') {
    b2Segment g = {V(L, 9), V(L, 11)};
    if (b2Distance(g.point1, g.point2) < 0.01f) return luaL_error(L, "segmento curto demais");
    s = b2CreateSegmentShape(b, &d, &g);
  } else {
    b2Vec2 pts[B2_MAX_POLYGON_VERTICES];
    int n = (lua_gettop(L) - 8) / 2;
    if (n < 3 || n > B2_MAX_POLYGON_VERTICES) return luaL_error(L, "polígono precisa de 3 a 8 vértices");
    for (int i = 0; i < n; i++) pts[i] = V(L, 9 + i * 2);
    b2Hull h = b2ComputeHull(pts, n);
    if (h.count < 3) return luaL_error(L, "polígono inválido ou pequeno demais");
    b2Polygon p = b2MakePolygon(&h, 0);
    s = b2CreatePolygonShape(b, &d, &p);
  }
  push_shape(L, s);
  return 1;
}
static int shape_destroy(lua_State *L) { b2DestroyShape(S(L, 1), true); return 0; }
static int shape_set(lua_State *L) {
  b2ShapeId s = S(L, 1);
  const char *what = luaL_checkstring(L, 2);
  if (what[0] == 'f') b2Shape_SetFriction(s, fmaxf(F(L, 3), 0));
  else if (what[0] == 'r') b2Shape_SetRestitution(s, fmaxf(F(L, 3), 0));
  else if (what[0] == 'd') b2Shape_SetDensity(s, fmaxf(F(L, 3), 0), true);
  else {
    b2Filter f = b2Shape_GetFilter(s);
    f.categoryBits = (uint64_t)luaL_checkinteger(L, 3);
    f.maskBits = (uint64_t)luaL_checkinteger(L, 4);
    b2Shape_SetFilter(s, f);
  }
  return 0;
}
static int shape_test(lua_State *L) { lua_pushboolean(L, b2Shape_TestPoint(S(L, 1), V(L, 2))); return 1; }

/* (tipo, corpoA, corpoB, colidir, ...) -> id */
static int joint_new(lua_State *L) {
  const char *kind = luaL_checkstring(L, 1);
  b2BodyId a = B(L, 2), b = B(L, 3);
  b2WorldId w = b2Body_GetWorld(a);
  if (B2_ID_EQUALS(a, b)) return luaL_error(L, "a junta precisa de dois corpos diferentes");
  bool collide = lua_toboolean(L, 4);
  b2Vec2 p = V(L, 5);
  b2JointId j;
  if (strcmp(kind, "rope") == 0) {
    b2DistanceJointDef d = b2DefaultDistanceJointDef();
    b2Vec2 q = V(L, 7);
    d.bodyIdA = a; d.bodyIdB = b; d.collideConnected = collide;
    d.localAnchorA = b2Body_GetLocalPoint(a, p);
    d.localAnchorB = b2Body_GetLocalPoint(b, q);
    float max = fmaxf(F(L, 9), 0.02f);
    d.length = fminf(fmaxf(b2Distance(p, q), 0.01f), max);
    d.enableSpring = true; d.hertz = 0; /* sem mola: só o limite */
    d.enableLimit = true; d.minLength = 0.01f; d.maxLength = max;
    j = b2CreateDistanceJoint(w, &d);
  } else if (strcmp(kind, "wheel") == 0) {
    b2WheelJointDef d = b2DefaultWheelJointDef();
    d.bodyIdA = a; d.bodyIdB = b; d.collideConnected = collide;
    d.localAnchorA = b2Body_GetLocalPoint(a, p);
    d.localAnchorB = b2Body_GetLocalPoint(b, p);
    d.localAxisA = b2Body_GetLocalVector(a, b2Normalize(V(L, 7)));
    j = b2CreateWheelJoint(w, &d);
  } else if (strcmp(kind, "motor") == 0 || strcmp(kind, "friction") == 0) {
    b2MotorJointDef d = b2DefaultMotorJointDef();
    d.bodyIdA = a; d.bodyIdB = b; d.collideConnected = collide;
    d.linearOffset = b2Body_GetLocalPoint(a, b2Body_GetPosition(b));
    d.angularOffset = b2RelativeAngle(b2Body_GetRotation(b), b2Body_GetRotation(a));
    d.correctionFactor = kind[0] == 'f' ? 0.0f : F(L, 5);
    d.maxForce = 10.0f * (b2Body_GetMass(a) + b2Body_GetMass(b));
    d.maxTorque = d.maxForce;
    j = b2CreateMotorJoint(w, &d);
  } else if (kind[0] == 'd') {
    b2DistanceJointDef d = b2DefaultDistanceJointDef();
    b2Vec2 q = V(L, 7);
    d.bodyIdA = a; d.bodyIdB = b; d.collideConnected = collide;
    d.localAnchorA = b2Body_GetLocalPoint(a, p);
    d.localAnchorB = b2Body_GetLocalPoint(b, q);
    d.length = fmaxf(b2Distance(p, q), 0.01f);
    j = b2CreateDistanceJoint(w, &d);
  } else if (kind[0] == 'r') {
    b2RevoluteJointDef d = b2DefaultRevoluteJointDef();
    d.bodyIdA = a; d.bodyIdB = b; d.collideConnected = collide;
    d.localAnchorA = b2Body_GetLocalPoint(a, p);
    d.localAnchorB = b2Body_GetLocalPoint(b, p);
    j = b2CreateRevoluteJoint(w, &d);
  } else if (kind[0] == 'w') {
    b2WeldJointDef d = b2DefaultWeldJointDef();
    d.bodyIdA = a; d.bodyIdB = b; d.collideConnected = collide;
    d.localAnchorA = b2Body_GetLocalPoint(a, p);
    d.localAnchorB = b2Body_GetLocalPoint(b, p);
    d.referenceAngle = b2RelativeAngle(b2Body_GetRotation(b), b2Body_GetRotation(a));
    j = b2CreateWeldJoint(w, &d);
  } else if (kind[0] == 'p') {
    b2PrismaticJointDef d = b2DefaultPrismaticJointDef();
    d.bodyIdA = a; d.bodyIdB = b; d.collideConnected = collide;
    d.localAnchorA = b2Body_GetLocalPoint(a, p);
    d.localAnchorB = b2Body_GetLocalPoint(b, p);
    d.localAxisA = b2Body_GetLocalVector(a, b2Normalize(V(L, 7)));
    j = b2CreatePrismaticJoint(w, &d);
  } else {
    b2MouseJointDef d = b2DefaultMouseJointDef();
    d.bodyIdA = a; d.bodyIdB = b;
    d.target = p;
    d.hertz = 5.0f;
    d.dampingRatio = 0.7f;
    d.maxForce = 1000.0f * b2Body_GetMass(b);
    j = b2CreateMouseJoint(w, &d);
  }
  lua_pushinteger(L, (lua_Integer)b2StoreJointId(j));
  return 1;
}
static b2JointId J(lua_State *L) {
  b2JointId j = b2LoadJointId((uint64_t)luaL_checkinteger(L, 1));
  if (!b2Joint_IsValid(j)) luaL_error(L, "love.physics: a junta já foi destruída");
  return j;
}
static int joint_destroy(lua_State *L) { b2DestroyJoint(J(L)); return 0; }
static int joint_target(lua_State *L) {
  b2JointId j = J(L);
  if (b2Joint_GetType(j) != b2_mouseJoint) return luaL_error(L, "setTarget só vale para MouseJoint");
  b2MouseJoint_SetTarget(j, V(L, 2));
  b2Body_SetAwake(b2Joint_GetBodyB(j), true);
  return 0;
}

/* (mundo, x1, y1, x2, y2) -> fixture, x, y, nx, ny, fração */
static int raycast(lua_State *L) {
  b2WorldId w = W(L, 1);
  b2Vec2 a = V(L, 2), b = V(L, 4);
  b2RayResult r = b2World_CastRayClosest(w, a, b2Sub(b, a), b2DefaultQueryFilter());
  if (!r.hit) return 0;
  push_shape(L, r.shapeId);
  push_vec(L, r.point);
  push_vec(L, r.normal);
  lua_pushnumber(L, r.fraction);
  return 6;
}
typedef struct { lua_State *L; int n; } Collect;
static float ray_hit(b2ShapeId s, b2Vec2 p, b2Vec2 n, float fraction, void *ctx) {
  Collect *c = ctx;
  lua_createtable(c->L, 6, 0);
  push_shape(c->L, s);
  lua_rawseti(c->L, -2, 1);
  float v[5] = {p.x, p.y, n.x, n.y, fraction};
  for (int i = 0; i < 5; i++) {
    lua_pushnumber(c->L, v[i]);
    lua_rawseti(c->L, -2, i + 2);
  }
  lua_rawseti(c->L, -2, ++c->n);
  return c->n < 1024 ? 1.0f : 0.0f;
}
/* todos os obstáculos do raio, sem ordem */
static int rayall(lua_State *L) {
  b2WorldId w = W(L, 1);
  b2Vec2 a = V(L, 2), b = V(L, 4);
  lua_newtable(L);
  Collect c = {L, 0};
  b2World_CastRay(w, a, b2Sub(b, a), b2DefaultQueryFilter(), ray_hit, &c);
  return 1;
}
static bool collect(b2ShapeId s, void *ctx) {
  Collect *c = ctx;
  push_shape(c->L, s);
  lua_rawseti(c->L, -2, ++c->n);
  return c->n < 4096;
}
static int query(lua_State *L) {
  b2WorldId w = W(L, 1);
  b2AABB box = {V(L, 2), V(L, 4)};
  if (box.lowerBound.x > box.upperBound.x || box.lowerBound.y > box.upperBound.y)
    return luaL_error(L, "queryBoundingBox: caixa invertida");
  lua_newtable(L);
  Collect c = {L, 0};
  b2World_OverlapAABB(w, box, b2DefaultQueryFilter(), collect, &c);
  return 1;
}

void hate_physics(lua_State *L) {
  static const luaL_Reg f[] = {
      {"world_new", world_new}, {"world_destroy", world_destroy}, {"world_gravity", world_gravity},
      {"world_step", world_step}, {"body_new", body_new}, {"body_destroy", body_destroy},
      {"body_get", body_get}, {"body_transform", body_transform}, {"body_velocity", body_velocity},
      {"body_set", body_set}, {"shape_new", shape_new}, {"shape_destroy", shape_destroy},
      {"shape_set", shape_set}, {"shape_test", shape_test}, {"joint_new", joint_new},
      {"joint_destroy", joint_destroy}, {"joint_target", joint_target}, {"raycast", raycast},
      {"query", query}, {"rayall", rayall}, {NULL, NULL}};
  luaL_newlib(L, f);
  lua_setglobal(L, "__phys");
}
