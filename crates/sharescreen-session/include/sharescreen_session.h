/*
 * sharescreen_session.h — ShareScreen session C ABI（M2 契約）。
 *
 * 由 sharescreen-session staticlib（libsharescreen_session.a）提供。
 * 所有回傳 char* JSON 皆為 heap 配置，呼叫方必須以 ss_session_string_free
 * 釋放（NULL pointer 允許傳入 ss_session_string_free，屬 no-op）。
 *
 * Handle（ss_session_handle_t*，opaque）規則：
 *  - 只能使用 ss_session_connect 回傳之指標（或 NULL）。
 *  - NULL handle：status/send 回 {"ok":false,"error":"null-handle"}；
 *    stop/free 安全 no-op。
 *  - ss_session_free 對每個 handle 恰好一次；free 後再使用該指標為
 *    未定義行為（C 對 raw-pointer handle 的標準限制）。
 *  - 函式可於呼叫方任何執行緒呼叫；8 KiB 內輸入 JSON；send 為
 *    非阻塞 try_send。
 *
 * 回傳 JSON 形狀（契約固定）：
 *  ss_session_init_identity / ss_session_trust：
 *    {"ok":true,"fingerprint":"<sha256hex>","certificate_path":"..."}
 *    {"ok":false,"error":"..."}
 *  ss_session_status：
 *    {"state":"connecting|connected|disconnected|error","error":null,
 *     "peer_fingerprint":"...","monitors":[
 *       {"id":"...","name":"...","x":0,"y":0,"width":1920,"height":1080,"scale":100}, ...]}
 *  ss_session_send：
 *    {"ok":true,"queued":true} 或 {"ok":false,"error":"queue-full|..."}
 *
 * input JSON（ss_session_send 的 json 參數；≤8192 bytes）：
 *    {"kind":"move","monitor":"...","x":10,"y":20}
 *    {"kind":"button","button":"left|right","down":true}
 *    {"kind":"key","vk":65,"down":true}        — vk 為 Windows virtual-key
 *    {"kind":"scroll","horizontal":false,"delta":120}
 *    {"kind":"release_all"}
 *  key/button/scroll 僅 在先有合法 monitor move 選取目標 後接受。
 *  move 之 x,y 為 monitor 本地像素，需在 [0,width)×[0,height)。
 */

#ifndef SHARESCREEN_SESSION_H
#define SHARESCREEN_SESSION_H
#include <stdbool.h>
#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct ss_session_handle ss_session_handle_t;

/* 建立或載入本機身分（私鑰存 Keychain/DPAPI）。回傳 JSON（string_free 釋放）。 */
char* ss_session_init_identity(const char* directory);

/* Erase only the macOS process cache after cancelling work on lock/sleep/exit.
 * Does not delete identity, change Keychain access controls or revoke trust. */
void ss_session_clear_cached_secrets(void);

/* 以明示 SHA-256 釘選對端憑證（certificate 為 PEM 檔路徑）。
 * 比對不符不寫入。回傳 JSON。 */
char* ss_session_trust(const char* directory, const char* certificate, const char* fingerprint);

/* 撤銷信任指紋。live session 由 serve 端動態檢查（≤1 心跳週期生效）。
 * 回傳 {"ok":true,"revoked":true|false} 或 {"ok":false,...}。 */
char* ss_session_revoke(const char* directory, const char* fingerprint);

/* 開始 mutual TLS 1.3 連線（非阻塞）。回 handle 或 NULL。 */
int64_t ss_host_frame(uint8_t* dst, size_t capacity, uint64_t ack);
char* ss_host_action(const char* directory, const char* request);
int32_t ss_desk_command(ss_session_handle_t* handle, int32_t action, const char* json);
/* Shared pointer: the agent's own mouse and keyboard drive this Mac's pointer. */
int32_t ss_session_shared_pointer(ss_session_handle_t* handle, int32_t active, int32_t on_peer);
char* ss_session_shared_events(ss_session_handle_t* handle);
void ss_session_shared_notify(ss_session_handle_t* handle, int32_t fd);
ss_session_handle_t* ss_session_connect_mode(const char* directory, const char* address, int clipboard_only);
/* Why the last open on this thread returned NULL, or NULL. Free with ss_session_string_free. */
char *ss_session_open_error(void);
ss_session_handle_t* ss_session_connect(const char* directory, const char* address);

/* Nonblocking authenticated read-only probe of a recently advertised endpoint.
   Probe handle is independent; free exactly once, on the same controller thread. */
void* ss_discovery_probe_start(const char* directory, const char* address, const char* fingerprint);
/* 平行探測已配對電腦的候選位址（JSON [{"address","wired"}]），有線先行 100 ms，最快通過指紋驗證者勝出。
 * 以 ss_link_probe_status 讀取、ss_link_probe_free 釋放。 */
/* 設定 Hello 送出的本機電腦名稱（過濾控制與雙向覆寫字元，最多 48 字）。保留名稱時回傳 1。 */
int32_t ss_set_display_name(const char* name);
void* ss_link_race_start(const char* directory, const char* candidates, const char* fingerprint);
void* ss_link_probe_start(ss_session_handle_t* handle, const char* address);
char* ss_link_probe_status(void* probe);
void ss_link_probe_free(void* probe);

/* 查詢狀態 JSON。NULL handle → {"ok":false,"error":"null-handle"}。 */
char* ss_session_status(ss_session_handle_t* handle);

/* 送出輸入（非阻塞）。隊列滿載/未連線/斷線 → {"ok":false,"error":...}。 */
char* ss_session_send(ss_session_handle_t* handle, const char* input_json);

/* 定型輸入（熱路徑）：不經 JSON、不配置字串。回傳 0 已排入；-1 NULL handle 或參數無效；
 * -2 未連線；-3 被拒（未開啟送出輸入、尚未選螢幕、越界或隊列滿載）；-4 內部錯誤（已攔截 panic）。
 * 低頻訊息（release_all）仍用 ss_session_send。 */
int32_t ss_session_send_move(ss_session_handle_t* handle, const char* monitor, int64_t x, int64_t y);
/* button：0 左鍵、1 右鍵。 */
int32_t ss_session_send_button(ss_session_handle_t* handle, int32_t button, bool down);
/* vk：Windows virtual-key code。 */
int32_t ss_session_send_key(ss_session_handle_t* handle, uint32_t vk, bool down);
/* delta：Windows wheel 單位。 */
int32_t ss_session_send_scroll(ss_session_handle_t* handle, bool horizontal, int64_t delta);

/* 停止（idempotent；斷線並釋放輸入）。NULL 安全。 */
void ss_session_stop(ss_session_handle_t* handle);

/* 釋放 handle（恰好一次）。NULL 安全。 */
void ss_session_free(ss_session_handle_t* handle);

/* 釋放本 crate 回傳之字串。NULL 安全。 */
void ss_session_string_free(char* pointer);

#ifdef __cplusplus
}
#endif


/* M3: main-run-loop control; video sender holds an independent session reference.
   Sender may submit on the encoder queue; free after callbacks stop, exactly once. */
#ifdef __cplusplus
extern "C" {
#endif
/* codec flags: bit 0 HEVC, bit 1 negotiated ordered IP, bit 2 0-255 color range (peer declared "full"). */
char *ss_prepare_profile(ss_session_handle_t *handle,const char *monitor,unsigned width,unsigned height,unsigned fps,int hevc);
char *ss_stream_prepare(ss_session_handle_t *handle, const char *monitor);
char *ss_stream_stop(ss_session_handle_t *handle);
/* Cursor overlay: only delivered after the receiver announced it (status video.cursor_overlay).
   The sender holds its own session reference and may be used from another thread; free it
   exactly once after that thread has stopped. Positions are encoded pixels of the 1920x1080
   stream. Image is premultiplied BGRA, rows from the top, at most 48x48. Position and image
   return 1 when queued; a full queue drops the update. */
void *ss_cursor_sender_create(ss_session_handle_t *handle);
int32_t ss_cursor_sender_position(void *sender,int32_t x,int32_t y,int32_t visible);
int32_t ss_cursor_sender_image(void *sender,uint32_t width,uint32_t height,uint32_t hot_x,uint32_t hot_y,const uint8_t *bgra,size_t length);
void ss_cursor_sender_free(void *sender);
/* Plain-text clipboard sharing. enable returns 1 when the agent supports it; call it after
   connecting and whenever the user changes the setting. offer hands over text the local
   user copied (1 when it will be sent). take returns text received from the agent or NULL;
   free it with ss_session_string_free. Main-loop only. */
int32_t ss_attachment_offer(ss_session_handle_t *handle,const char *wire);
char *ss_attachment_take(ss_session_handle_t *handle);
/* Files (0.15): sent from disk, received into a private temporary folder until saved.
 * ss_file_offer and ss_file_take return NULL on success or an error message; free it with
 * ss_session_string_free. ss_file_take discards the file when path is NULL. */
char *ss_file_offer(ss_session_handle_t *handle,const char *path,const char *name);
char *ss_files_json(ss_session_handle_t *handle);
char *ss_file_take(ss_session_handle_t *handle,uint64_t id,const char *path);
/* Copy and paste of files (0.15). ss_paste_announce takes a JSON array of {"path","name"}
 * (empty: the clipboard no longer holds files). ss_paste_start asks for the peer's copied files
 * (request 1) or sends this Mac's (request 0). Both return NULL or an error message to free with
 * ss_session_string_free. ss_paste_json reports the state. */
char *ss_paste_announce(ss_session_handle_t *handle,const char *files);
char *ss_paste_start(ss_session_handle_t *handle,int32_t request);
void ss_paste_cancel(ss_session_handle_t *handle);
char *ss_paste_json(ss_session_handle_t *handle);
int32_t ss_image_sync(ss_session_handle_t *handle,int32_t enabled);
int32_t ss_clipboard_enable(ss_session_handle_t *handle,int32_t enabled);
int32_t ss_clipboard_offer(ss_session_handle_t *handle,const char *text);
char *ss_clipboard_take(ss_session_handle_t *handle);
void *ss_video_sender_create(ss_session_handle_t *handle, uint64_t stream);
const char *ss_stream_release(void);
int32_t ss_video_sender_ready(void *sender);
int32_t ss_video_sender_take_refresh(void *sender);
int32_t ss_video_sender_frame(void *sender,const uint8_t *data,size_t length,uint64_t frame);
void ss_video_sender_free(void *sender);
/* 0.4 quick pairing: async and cancellable; only creates identity/trust, never input.
   Address is a numeric local IPv4 endpoint on the dedicated pairing port (53002).
   Status string is freed with ss_session_string_free. Handle is freed exactly once. */
void *ss_pairing_client_start(const char *directory,const char *address,const char *code,const char *device_name);
char *ss_pairing_client_status(void *client);
void ss_pairing_client_free(void *client);
#ifdef __cplusplus
}
#endif

#endif /* SHARESCREEN_SESSION_H */
