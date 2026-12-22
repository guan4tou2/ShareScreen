/*
 * sharescreen_core.h: pure-data C ABI of libsharescreen_core.a.
 *
 * JSON in, JSON out. Every returned char* is heap memory owned by the caller;
 * free it with ss_string_free (NULL is allowed). A Rust panic never crosses
 * this boundary: string functions then return {"ok":false,"error":"internal-panic"}.
 * crates/sharescreen-session/tests/ffi_header.rs checks every prototype below
 * against the Rust signature.
 */
#ifndef SHARESCREEN_CORE_H
#define SHARESCREEN_CORE_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Validated immutable input router. Free a non-NULL result exactly once. */
void *ss_input_router_create(const char *layout_json);
/* Writes block index, global x/y, local x/y into output (at least 5 values).
   Returns 1 on success, 0 for NULL handles, short buffers or invalid motion. */
int32_t ss_input_router_step(const void *router, int64_t x, int64_t y, int64_t dx, int64_t dy, int64_t *output,
                             size_t output_len);
void ss_input_router_free(void *router);
char *ss_input_route_step(const char *request_json);

char *ss_arrange_apply(const char *baseline_json, const char *working_json, const char *displays_json,
                       uint64_t generation, uint64_t now_ms);
char *ss_arrange_drag(const char *working_json, const char *id, int64_t dx, int64_t dy);
char *ss_arrange_magnetic_drag(const char *working_json, const char *id, int64_t dx, int64_t dy, int64_t radius,
                               bool attach);
char *ss_arrange_validate(const char *working_json);
char *ss_displayset_from_json(const char *json);

/* Frees strings returned by this library and by libsharescreen_macos.a. */
void ss_string_free(char *pointer);

#ifdef __cplusplus
}
#endif
#endif /* SHARESCREEN_CORE_H */
