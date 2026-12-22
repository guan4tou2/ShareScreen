/*
 * sharescreen_macos.h: display detection C ABI of libsharescreen_macos.a.
 * Results are JSON; free them with ss_string_free from sharescreen_core.h.
 */
#ifndef SHARESCREEN_MACOS_H
#define SHARESCREEN_MACOS_H

#ifdef __cplusplus
extern "C" {
#endif

/* {"ok":true,"local":true,"displays":[...]} for this Mac's active displays. */
char *ss_detect_displays(void);
/* Labelled demo layout for the arrangement editor before pairing ("demo":true). */
char *ss_demo_displayset(void);

#ifdef __cplusplus
}
#endif
#endif /* SHARESCREEN_MACOS_H */
