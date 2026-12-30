# ShareScreen Protocol

協定版本：`PROTOCOL_CURRENT = (0, 1)`（major 0、minor 1，定義在 `crates/sharescreen-protocol/src/frames.rs`）。協定版本與 App 版本（根目錄 `VERSION`）分開計算；0.3 之後新增的訊息都以能力協商與 optional 欄位加入，沒有提升協定版本。

傳輸分兩路：control/input（可靠、有序）與 video（獨立通道，避免大畫格阻塞
按鍵釋放）。M2 已提供 TCP + mutual TLS 1.3 控制／輸入通道；M3 另提供已綁定控制 session 的影像通道。
**在加密配對完成前，任何非 loopback 輸入注入皆為禁止**。

## Frame 形式

```
control frame: 4-byte LE length (u32) + JSON encoding(Envelope)
video frame  : 定長二進位 header + H.264 Annex B（見「M3 Binary Video 與切換」；上限 6 MiB）
```

- `MAX_FRAME = 16 KiB`（control），`MAX_FRAME_VIDEO = 6 MiB`。
- `Envelope.protocol = [major, minor]`；major 不同或 minor > 本端即拒：
  `ProtocolError::VersionMismatch`。
- `seq` 單調遞增；低於或等於最後接受值→ `ProtocolError::Sequence`（防重放）。
- `session_id`／`generation` 由配對協商與 reducer 維護；過期
  generation 的回覆由核心 reducer 忽略並留 note。

## Message set

| type | 說明 |
|---|---|
| `hello` | 開場：公開 ID 指紋、app version |
| `capabilities` | max_protocol、codecs(H264)、receiver、virtual_display、權限狀態 |
| `prepare-mode` | 請求切換至 Mac 延伸桌面；width/height/fps |
| `ready` | 對端就緒（附 generation） |
| `commit-mode` | 首幀確認後提交 |
| `abort` | 回滾通知（reason token） |
| `heartbeat` | t_ms |
| `input` | 輸入事件（generation 綁定） |
| `release-all` | 釋放所有注入 |
| `error` | code（英文 token）+ message（不得含機密） |

Input kind：`MouseMove`、`MouseButton`、`Scroll`、`Key`、`MouseAbsoluteMove`。

協定 crate 內的 `VideoMsg`（`frame_id`、`timestamp_ms`、`codec`、`keyframe`、
`codec_configuration`、`data`，bytes 以 base64 表示）是早期的 JSON 型別，只供模擬使用。
實際影像傳輸使用下方「M3 Binary Video 與切換」的二進位格式。

## 未支援 / 待實作（明示）

- **其他 codec／視訊 JSON**：M3 runtime 使用下述定長 binary framing；早期 VideoMsg JSON 型別保留供模擬，非實際傳輸。
- **配對**：配對碼流程在獨立的 TCP 53002 listener 上進行，不屬於本文件的控制協定；見 PAIRING.md。人工交換公開憑證保留為進階備援。
- **序列窗**：僅嚴格遞增，無亂序緩衝。
- **控制訊息編碼**：控制與輸入訊息是 JSON。影像已使用二進位格式，不經 base64。
- **未知 type**：serde 標籤層直接拒收。

## 相容性

- 版本檢查做在 encode 與 decode 兩端。
- 新增欄位一律 optional（serde default），舊端可安全跳讀；移除欄位或
  改變型別視為 major bump。

## M2 Session 規則

TLS 僅允許 1.3；雙端釘選 SHA-256 葉憑證，仍透過 rustls/ring 驗證握手簽章。自簽憑證模式不另外強制 DNS 名稱或有效期；人工核對與撤銷為信任依據。

client Hello 帶隨機非零 u64 session nonce；server 驗證 public_id 等於 TLS peer 指紋，回 Hello 與 Capabilities。M2 的 Envelope session_id／generation 及 InputEvent.generation 均等於此 nonce；不同即關閉 session。seq 嚴格遞增，統一由單一 writer 按實際寫出順序產生，包含心跳。

Capabilities 帶 `monitors: [{id,name,x,y,width,height,scale}]`，x/y 為 Windows 原生 desktop 像素原點，width/height 為實體像素；scale 為百分比。Mac 以 scale 轉換排列邏輯尺寸，傳輸 move 為選取 monitor 的本地像素。

心跳每 1 秒；3 秒未收到 frame 撤銷 session。client DNS／TCP／TLS／應用握手共限 5 秒；Agent TLS 與應用握手亦共限 5 秒。header 讀取有固定期限，body 收齊限 2 秒（不因每次收到片段而延長），寫出單幀限 2 秒。控制 frame 16KiB、送出佇列 256 項；滿載撤銷 session，不丟棄 key-up 後繼續。

M2 只接受 Hello、Capabilities、Heartbeat、Input、ReleaseAll、Error 的角色合法子集；M3 runtime 使用下述 Stream* 訊息；早期 PrepareMode／Ready／CommitMode 型別仍未接線。輸入越界、未選取 monitor、序號重播、未知訊息、錯誤 session／generation、後端注入失敗均撤銷控制。ReleaseAll 清除 monitor 選取，下一輪必須先送有效 move。

FFI client 額外要求本機控制迴圈存活租約：主 run loop 定期 ss_session_status 續租；3 秒未續租撤銷 session，即使背景 TLS 收送仍正常也不能維持遠端輸入。

## M3 Binary Video 與切換

Capabilities.fullscreen_receiver + codecs.h264 表示支援 M3；monitors 可帶 is_internal（true/false/null）。0.5 起接收目標可以是內建、外接或角色未知的螢幕，由使用者明確選擇，兩端共用目標幾何驗證。

0.15 起，影像接收端在 Capabilities 加上 `video`，宣告自己能解碼的格式：`codecs`（`jpeg`、`h264_intra`、`h264_inter`、`hevc_inter`、`hevc_444`）、`max_width`、`max_height`、`max_fps` 與 `color_ranges`（`studio`、`full`）。送出端只選接收端宣告的格式與上限，不再要求兩端版本相同；接收端收到 StreamPrepare 時也依自己宣告的能力再檢查一次，不支援就以錯誤拒絕。舊版接收端沒有這個欄位，送出端依版本推導：同版本沿用 0.14 的全部格式（Windows：獨立幀與低延遲 H.264、HEVC，最高 4K60；Mac：JPEG 與 1080p30 低延遲 H.264）；不同版本只用 0.14 本來就不檢查版本的格式（Windows：獨立幀 H.264；Mac：JPEG）。舊版接收端收到低延遲串流仍以 `stream version mismatch` 明確拒絕。

`video.any_aspect`（0.15，預設 false，false 時不送出）表示接收端接受三種 16:9 尺寸以外的畫面：寬為 16 的倍數、高為 8 的倍數、兩邊介於 480 至 4096、像素數不超過 3840×2160。送出端只在接收端宣告時才依對方螢幕比例改變尺寸，否則維持 16:9。StreamPrepare 可帶 `color_range`（0.15）：`full` 表示 0–255；省略或 `studio` 表示 16–235。送出端只在接收端的 `color_ranges` 含 `full` 時才送 `full`；接收端未宣告卻收到 `full`，或收到未知值，都以錯誤拒絕。StreamPrepare 也可帶 `chroma`（0.15）：`444` 表示低延遲 HEVC 4:4:4；省略表示 4:2:0。送出端只在接收端的 `codecs` 含 `hevc_444`、而且串流是低延遲 HEVC 時才送 `444`；接收端未宣告、不是低延遲 HEVC，或收到未知值，都以錯誤拒絕。舊版接收端不宣告 `hevc_444`，因此不會收到這個欄位。

控制訊息：stream-prepare(stream_id,monitor)、stream-ready(stream_id,grant[,cursor_overlay])、stream-presented(stream_id,frame_id)、stream-commit、stream-committed、stream-stop、stream-stopped、stream-failed(stream_id,reason)。所有 Envelope session_id／generation 仍為控制 nonce；stream_id 為每次交易獨立非零 random ID。Late/cancelled ACK 忽略，不能復活交易；有效交易在首幀繪製前不得 commit。

### 游標疊加（0.8.0）

接收端能自行繪製傳送端游標時，在 stream-ready 加上 `cursor_overlay: true`。這個欄位為 false 時不序列化，所以不支援的接收端送出的訊息與舊版完全相同；傳送端讀不到欄位就視為不支援，並繼續把游標錄進影像。協定版本不變，仍是 0.1。

只有在接收端宣告支援之後，傳送端才送出下列兩種訊息（Mac → Windows）：

- `stream-cursor(stream_id, x, y, visible)`：游標熱點在 1920×1080 基準平面的位置；位置可超出畫面邊緣最多 48 像素。
- `stream-cursor-image(stream_id, width, height, hot_x, hot_y, bgra)`：游標圖案，預乘 alpha 的 BGRA，由上而下逐列，base64。寬高各 1–48，熱點必須在圖內，位元組數必須等於 width×height×4。最大的 48×48 圖案編碼後約 12.3 KiB，在 16 KiB 的控制訊框內。

接收端只在 stream_id 等於目前的串流、且串流處於 ready／presented／active 時採用；過期串流的訊息直接忽略。位置或圖案不合法視為協定錯誤。游標訊息可以遺失：傳送端的控制佇列滿載時直接丟棄該筆，不會像輸入事件那樣撤銷 session。接收端在收到圖案之前顯示內建箭頭。

第二條 TLS 的第一個控制 frame 為 video-open，seq=1、相同控制 nonce／generation，帶 stream_id 和 64-hex 一次性 grant。TLS peer fingerprint 必須與控制端完全相同，即使另一裝置也在信任清單仍拒絕。拒絕影像握手不影響正常控制連線。

```
8 bytes  magic "SSVIDEO1"
8 bytes  stream_id (LE u64)
8 bytes  frame_id  (LE u64)
4 bytes  body_length (LE u32)
N bytes  H.264 Annex B (SPS + PPS + IDR) or HEVC Annex B (VPS + SPS + PPS + IDR)
```

影格最多 6MiB，frame ID 嚴格增加，限制到 i64::MAX/333333 以安全映射 Windows sample time。frame_id=0/body_length=0 為影像 keepalive，其他空 body 不接受。Header 3 秒、body 與 write 2 秒固定期限；prepare 後 8 秒未繪製首幀回滾。靜態桌面可持續 keepalive，不累積重複畫面。

所有畫面獨立解碼，最新單槽可替換舊 IDR。只有繪製後發送 stream-presented，client 才 commit；server 回 stream-committed 後，Mac 才啟用新的 input binding。正常 stop 確認關閉視窗後回 stream-stopped。控制斷線關閉兩路；影像單獨失效以 stream-failed 回報並還原 Windows。

## 連線診斷協商

Hello.body.platform 為可選字串，值為 macos 或 windows，0.14.11 起送出。接收端只接受這兩個值，其他值與缺省都視為未知，不據此推論功能。探索廣播的 TXT 另帶 os 提示，只供裝置清單顯示，信任與功能仍以 TLS 身分與 Hello 為準。

Hello.body.display_name 為可選字串（0.15 起），是送出端的電腦名稱。接收端先過濾控制字元、零寬與雙向覆寫字元，合併空白，最多保留 48 字；過濾後為空就視為未提供。名稱只供裝置清單顯示，信任一律以指紋為準。沒有名稱時欄位不送出，0.14 對端看到的 Hello 與以前相同；0.14 對端送來的 Hello 沒有名稱，清單照舊顯示指紋前 8 碼。

Hello.body.network_diagnostics 與 Capabilities.body.network_diagnostics 缺省 false；Capabilities.network 可缺省 null。MonitorInfo.connector 缺省 null，為 OS 訊號類型。新 client 與舊 Agent 只使用既有心跳，不送未協商的新訊息。

- LinkPing `{token:u64}` / LinkPong `{token:u64,network:NetworkInventory|null,video_stats?:VideoStats}`：沿用控制通道 seq、nonce/generation、防重播與上限。Server 回應 read-only inventory，Client 只接受自己 pending token 的資料。
- LinkProbe / LinkProbeAck `{public_id:SHA256}`：在獨立已驗證 TLS 首幀中使用，seq=1、非零獨立 session_id、generation=session_id；ACK 必須同值、同指紋。不能混入既有控制管線。此連線不建立控制權或模式。
- NetworkInventory：adapters `{id,name,kind,up,addresses,link_speed_bps}`、listeners（完整 IP:port）、error（可為 null）。kind 限 wifi/ethernet/thunderbolt/other，不按 label 猜測。JSON inventory≤10KiB，最多 16 介面、8 IP/介面、8 listeners；listener 不能 wildcard／multicast／port 0／hostname。地址為觀察值，是否可達仍需驗證。

新變體使用前需能力協商，不提升既有 protocol (0,1)。未協商／錯誤角色的 Ping/Pong 拒絕；失配／晚到的 Pong 不更新樣本。Probe 的連線數量限制與讀寫期限沿用 Agent，應用層查詢上限三秒。

## M4 探索與顯示器 metadata

MonitorInfo 新增 optional stable_id，預設 None 保持舊訊息相容；同一回報中的重複 stable_id 清除。事件仍以本次 monitor id 定位，stable_id 僅用於排列／目標重新綁定。

LinkProbeAck 可帶 optional NetworkInventory，沿用 10KiB inventory 與 16KiB control 限制。已知路徑 probe 仍需最近 60 秒由活躍原 peer 宣告；discovery probe 是另一入口，只允許已在 trust pin 集合中的 expected leaf 及 private／link-local IPv4（loopback 供測試），TLS client pin 縮為該 leaf。兩者都使用獨立 nonce／generation／seq=1，不發 Hello、不取得控制 lease、不影響活躍輸入。

DNS-SD _sharescreen._tcp.local 廣播 full public fp、pv、SRV port 與 A 位址。Windows 端以 mdns-sd（Apache-2.0 OR MIT）實作廣播與查詢，只啟用已建立 listener 的介面；instance 與 host 名稱沿用舊版格式（ShareScreen-指紋前 12 碼、ss-指紋前 12 碼.local）。這是未驗證 hint，不能取代 PEM 信任、不能把廣播中的 fingerprint 自動加入 TrustStore。Windows 僅在已建立 listener 的介面公告，停止／地址更新送 TTL 0 goodbye。Mac 最多 16 個 service／每個 8 位址，不掃描 IP 範圍。

Guardian JSON IPC 為本機匿名 pipe，不是區網協定。每筆最多 4096 bytes，Request 包含 seq 與 tagged command，Reply 原樣確認 seq；Pulse 500ms、失聯 3 秒永久撤銷、回覆 2 秒超時。SendInput 僅由 guardian 執行，held set 不由 network worker 的退出清理負責。詳細見 M4_IMPLEMENTATION.md。

VideoStats 為可省略數字量測：stream_id、received_fps_milli／painted_fps_milli／overwritten_fps_milli、decode_us／convert_us／paint_us、width／height。stream_id 非零、尺寸 1..32768、影格率最高 1000 fps、分段均值最高 5 秒；不合理統計忽略，不影響輸入授權。統計只由目前 active receiver 提供，沿用認證控制通道與 LinkPong token／seq 驗證，不包含影像或輸入事件。

### 0.5.7 optional pointer handoff and telemetry

`release-all.body.returning_to_mac` defaults to false and is omitted when false. `release_all` FFI accepts the same flag. Only true during a normal ownership return; after a successful release and only with the session's active receiver, the native backend may park its pointer under that receiver. Emergency releases, teardown, missing/inactive receiver do not park. Older receivers ignore the added field; deploy both ends for the new behavior.

`link-pong.body.input_stats` is optional: successful inbound mouse-move handling sample count (1–512), mean/max microseconds (mean ≤ max ≤ 2,000,000). Bounded last-two-second samples include protocol/trust/guard/native injection, no coordinates or key data. Measurements bind to a matching pending probe and expire after three seconds. No changes to sequence, nonce, trust checks, input order or queue limits.

`link-pong.body.video_arrivals` is optional (0.15): `{stream_id:u64, frames:[[frame_id,u64 µs],…]}`, at most 90 entries. The receiver lists frames that finished arriving since the previous pong, timed on its own monotonic clock from the stream's first frame. The sender pairs each id with the time it started writing that frame; arrival minus send carries a constant clock offset, so the sender reports the median of the last second above the ten-second minimum as `video_queue_ms`. Older peers ignore the field and never send it; the sender then reports no queue. Reports for another stream are ignored.

`stream-presented.body.refresh` is optional (0.15, default false). While a stream is active the receiver sends `stream-presented` again with `refresh: true` when it lost its reference frames, for example after the Windows receiver replaced its GPU decoder with the software one; at most every 250 ms. The sender forces a key frame on its next frame. Controllers older than this field ignore `stream-presented` once the stream is active, so the request is harmless to them.

## 剪貼簿文字（0.9.1）

Agent（Windows）能共用剪貼簿時，在 Capabilities 加上 `clipboard_text: true`。舊版 Agent 沒有這個欄位，Controller 視為不支援，不送出任何剪貼簿訊息。協定版本不變。

- `clipboard-state(enabled)`：Controller → Agent。使用者的開關。Agent 收到 `enabled: true` 之前不送出也不接受文字；收到 false 後立即停止並丟棄傳到一半的內容。Agent 送出這個訊息視為協定錯誤。
- `clipboard-chunk(transfer, index, count, data)`：雙向。`data` 是 UTF-8 位元組的一段，base64，每段 1–8,192 位元組；`count` 為 1–32，所以單筆文字最多 256 KiB。同一個 `transfer` 的各段依序到達，`index` 由 0 起算。

接收端在 `index` 為 0 時開始新的組合；順序不對、`transfer` 或 `count` 與進行中的不同時，放棄這筆。全部收齊後整體必須是合法的 UTF-8，否則丟棄。`count` 為 0 或超過 32、`index` 不小於 `count`、`data` 為空或超過 8,192 位元組，視為協定錯誤。

兩端都不把剛收到的文字再送回去。文字由寫入迴圈每 250 ms 檢查一次並直接寫出，不經過輸入事件使用的有界佇列。

## 0.10.0 連線用途與能力

通過雙向 TLS 身分檢查後，兩端在 Hello 的可選 roles 欄位提供 send_input、receive_input、send_video、receive_video、text。對端宣告接收且本端宣告傳送，才允許該方向。若兩個方向同時成立，該項預設關閉。文字需要雙方支援，另由 ClipboardState 明確啟用。

協商結果以本端為準保存在本次 session 的 OnceLock，重新連線才會變更。0.10.0 的正式後端僅提供 Mac 傳送及 Windows 接收鍵鼠與影像，不能直接透過修改握手變更權限。只允許文字時不回傳螢幕清單，不啟動畫面，拒絕輸入。舊端沒有 roles 時，一般模式採既有控制端與接收端方向；若本機要求僅剪貼簿，舊端不得降級為完整共享。

0.15 起兩端 App 都不再發起僅剪貼簿連線（移除 Mac 的 clipboard_only 設定與 Windows 的 `--clipboard-only`），session 仍接受 0.14 對端發起的僅剪貼簿協商並照上述規則限制。Windows 若保存的是舊的 `sharing-mode=text`，背景不自動開始共享，等使用者手動開始。0.11.0 的斷線交換方向（Mac `ss_receive_input`）同時移除；連線期間的雙向鍵鼠改用共用游標。

## 0.11.0 反向輸入

只有主動授權的 Mac 才在 Hello 送出 input_target 雙整數陣列，表示主螢幕邏輯寬與高，單邊 1 至 32768。此時 roles 只允許 receive_input。Windows 一般共享程序需有控制視窗後端，才同意 send_input。雙方以 primary 當作工作階段內唯一目標，不套用 Windows 的原生螢幕清單。文字模式或未支援的舊端不能開啟反向控制。交換方向以斷開舊連線並重新驗證完成。

## 0.13.0 相容欄位與小檔

StreamPrepare 與 StreamReady 可帶 profile 四元組 [寬, 高, fps, hevc]。預設省略，等同 [1920,1080,30,false]。只接受 1920×1080、2560×1440、3840×2160（接收端宣告 `any_aspect` 時另含上述自由尺寸）和 30/60 fps，回覆必須一致。HEVC Annex B 每包須含 VPS、SPS、PPS、IDR。獨立游標位置沿用 1920×1080 正規化座標。

手動小檔使用文字通道，格式為 ShareScreen-File/1:標準Base64檔名:標準Base64內容，檔名 UTF-8 最多 1024 bytes，資料最多 184320 bytes。名稱只供顯示，接收方決定新路徑。符合此格式的文字亦視為待另存資料。沿用剪貼簿最新值語意，無送達回執或續傳。

## 0.14.1 分離附件

僅在雙端 0.14 以後且共用剪貼簿已啟用時傳送 AttachmentChunk。每塊最多 8192 bytes，非末塊必須剛好 8192 bytes，依 transfer、index、count 順序重組。資料為 ShareScreen-File/1 的 UTF-8 檔名與資料 Base64 封裝，或 ShareScreen-PNG/1: 加 Base64。檔案最多 16 MiB；雙方 Hello.features 都列出 `large-files`（0.15 起）時最多 256 MiB，送出端從磁碟逐塊讀取，接收端逐塊解碼寫入僅本人可讀（0600）的暫存檔，完成後排入最多 8 筆的待收佇列，佇列滿時讀完並丟棄新檔案而不中斷連線。新端對 0.14 對端維持 16 MiB 上限，0.14 對端仍以舊格式收送。PNG 自動同步最多 4 MiB，仍在記憶體中組合。文字沿用 ClipboardChunk 及 256 KiB 上限。AttachmentMode 請求和回覆雙向協商 PNG。停用或斷線時清除待送、接收、未完成的組合與未另存的暫存檔；程序異常結束留下的暫存資料夾超過一天後清除。未提供送達回執。

## 0.15 複製貼上檔案

雙方 Hello.features 都列出 `file-paste`，且共用剪貼簿開啟時才使用。任一端沒有列出時，雙方都不送以下訊息；收到時視為錯誤（`unexpected-file-paste`）。舊版對端看不到這些訊息，仍可送出 0.14 的檔案。

| 訊息 | 方向 | 欄位 | 意義 |
|---|---|---|---|
| `clipboard-files` | 雙向 | `transfer`、`files`（`{name, size}`，最多 32 個，檔名合計 8 KiB 內，單檔不超過檔案上限）、`push`（預設 false，false 時省略） | 送出端剪貼簿現在有這些檔案；`files` 為空表示不再有。`push` 只能由主控端送，表示檔案隨後依序送達，供對方貼上 |
| `file-paste-request` | 主控端到 agent | `transfer` | 主控端要貼上對方宣告的檔案 |
| `file-paste-ready` | agent 到主控端 | `transfer` | agent 已把推送的檔案全部放上剪貼簿，主控端可送出貼上鍵 |
| `file-paste-failed` | 雙向 | `transfer`、`reason`（顯示前截到 200 字元） | 放棄這次貼上；不貼上任何檔案 |

檔案內容沿用 `AttachmentChunk` 與 `ShareScreen-File/1`，順序與宣告相同；名稱或大小不符時整次貼上失敗。收到 `file-paste-failed` 或取消時，傳送端在檔案中途停止，接收端丟棄傳到一半的檔案。貼上沒有逾時；斷線即結束。
