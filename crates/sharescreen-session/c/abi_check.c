/* ABI 一致性檢查：header 的每個函式符號都必須存在於 staticlib。
 * 只取位址不呼叫；由連結器驗證符號存在。 */
#include "sharescreen_session.h"

const void* const ss_abi_check_symbols[] = {
    (const void*)&ss_session_init_identity,
    (const void*)&ss_session_trust,
    (const void*)&ss_session_revoke,
    (const void*)&ss_session_connect,
    (const void*)&ss_session_status,
    (const void*)&ss_link_probe_start,
    (const void*)&ss_discovery_probe_start,
    (const void*)&ss_link_probe_status,
    (const void*)&ss_link_probe_free,
    (const void*)&ss_session_send,
    (const void*)&ss_session_stop,
    (const void*)&ss_session_free,
    (const void*)&ss_session_string_free,
    (const void*)&ss_stream_prepare,
    (const void*)&ss_stream_stop,
    (const void*)&ss_clipboard_enable,
    (const void*)&ss_clipboard_offer,
    (const void*)&ss_clipboard_take,
    (const void*)&ss_cursor_sender_create,
    (const void*)&ss_cursor_sender_position,
    (const void*)&ss_cursor_sender_image,
    (const void*)&ss_cursor_sender_free,
    (const void*)&ss_video_sender_create,
    (const void*)&ss_video_sender_frame,
    (const void*)&ss_video_sender_free,
    (const void*)0,
};
