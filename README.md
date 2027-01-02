# DL8 — Rust + 原生 Win32 GUI 的 aria2 下載管理器

DL8 是一個從零打造的 Windows 桌面下載管理員：下載引擎採用 **aria2 1.37.0**（透過 JSON-RPC 控制，`aria2c.exe` 隨程式附帶），介面是 **100% 原生 Win32 GUI**（Rust 2021 + `windows` crate：選單、`ToolbarWindow32`、`SysTreeView32`、`SysListView32`、`msctls_statusbar32`、GDI 自繪進度條與分片圖、原生對話框、懸浮窗、系統匣圖示）。沒有 WebView、Electron、Tauri、egui／iced／slint 或任何 Web 技術。

- 專案：<https://github.com/abbychau/DL8>
- 官網（daisyUI，DL6 號事件梗；DL8 命名來自 8-Zip）：<https://abbychau.github.io/DL8/>
- Releases：<https://github.com/abbychau/DL8/releases>
- 專案位置：`C:\Users\abbym\Desktop\8-dl`
- 執行檔：`dist\dl8.exe`（與 `dist\aria2c.exe`、`dist\dl8-nmhost.exe` 放在同一資料夾即可執行）
- 設定：`HKCU\Software\DL8\Settings`
- 資料：`%LOCALAPPDATA%\DL8\`（`tasks.json`、`session.aria2`、`aria2.log`、`chrome\`）
- 預設下載資料夾：`%USERPROFILE%\Downloads\DL8`

![DL8 主視窗](docs/main.png)

---

## 本輪更新（7 項要求對照）

| # | 要求 | 實作 |
|---|---|---|
| 1 | About 不用寫「仿 FlashGet」 | 關於對話框改為中性描述（Rust、原生 Win32 GUI、aria2 引擎），移除所有 FlashGet 字樣，並加上專案與官網網址；E2E `s13_about` 會檢查 child text 不含 FlashGet |
| 2 | 軟件改叫 DL8 | 全專案改名：程式名 DL8、`dl8.exe`、`dl8-nmhost.exe`、`HKCU\Software\DL8`、`%LOCALAPPDATA%\DL8`、`Downloads\DL8`、ProgID `DL8.Torrent` / `DL8.Metalink` / `DL8.Magnet`、mutex `Local\DL8_SingleInstance_Mutex`、視窗標題、關於、選單、i18n 四語字串、README、官網 |
| 3 | Icon 要更清晰、不可以 blurred | 重寫 `tools/gen_icons.py`：1024px 母稿、純色平面粗筆畫、無陰影／漸層；每個 ICO 產生 17 種精確尺寸（16–256，含 100%／150%／200% DPI 用的大小），主程式與工具列圖示全部重生；關於對話框也修正 `STM_SETICON` 訊息常數，圖示現在正確顯示 |
| 4 | Options 控制項後面的灰方塊要修復 | 原因是選項頁的頁籤主體是主題色 `RGB(249,249,249)`，而標籤／核取方塊以 `COLOR_BTNFACE`（240）填背景。新增 `DialogUi::adopt_tab_background()`：用 `WM_PRINTCLIENT` 把頁籤畫到記憶體 DC 取樣實際底色，建立同色 `HBRUSH` 給靜態文字與按鈕控制項；選項與新增下載頁面都不再出現灰方塊（截圖 `docs/options.png`、`docs/options-integration.png`、`docs/add-download.png`） |
| 5 | 加入 Chrome 整合的 option | 選項新增第六分頁「整合」：檔案關聯＋Chrome 整合。勾選後按套用／確定會註冊 `HKCU\Software\Google\Chrome\NativeMessagingHosts\com.dl8.nmhost`、寫出原生訊息主機 manifest 與 MV3 擴充功能到 `%LOCALAPPDATA%\DL8\chrome\extension`；附 `dl8-nmhost.exe` 原生訊息主機與 `chrome-extension/` 原始碼。詳見下方「Chrome 整合」 |
| 6 | 參考 8-zip 做 daisyUI page，改叫 DL8，用 DL6 號事件梗介紹 | `web/`（Tailwind CSS 4 + daisyUI 5，沿用 8-zip 的 light/dark 主題與截圖彈窗）建置到 `web/dist`，部署到 GitHub Pages：<https://abbychau.github.io/DL8/>。頁面含 DL6 號事件梗介紹、DL6 vs DL8 比較表、功能、Chrome 整合教學、真實截圖、下載區、FAQ，並連結 <https://w.atwiki.jp/aniwotawiki/pages/418.html> |
| 7 | 先確定 GitHub repo 名字，寫進 About 和 page | 已建立公開 repo **`abbychau/DL8`**（<https://github.com/abbychau/DL8>），Pages 網址 <https://abbychau.github.io/DL8/>；About 與官網皆已寫入 |
| 17 | 內容頁 textbox 太貼、hover 閃；有用資料要有 copy button | 屬性列改為間距 24 px（edit 高 22 → 列間 2 px 空隙），對話框高度 632；檔名／網址／儲存路徑／GID 右側新增「複製」按鈕（IDs 410–413，`shell::set_clipboard_text`），儲存路徑複製為反斜線 Windows 路徑；已用實際對話框截圖（`docs/properties.png`）與複製 URL 實測。 |
| 16 | list 的 file 要加入 copy file path | 新增命令 `CMD_COPY_PATH`（1013）與 `cmd_copy_path`：Edit 選單與清單右鍵選單加入「複製檔案路徑」，多選時一行一個完整路徑，狀態列顯示「已複製 N 個檔案路徑。」 |
| 15 | 按「啟動 DL8」出現「The message port closed before a response was received」 | 原因：popup 透過 `chrome.runtime.sendMessage` 呼叫背景 service worker，舊 worker 快取沒有 `launch-host` 處理器或已被回收，導致 port 關閉。`popup.js` 改為直接 `chrome.runtime.sendNativeMessage("com.dl8.nmhost", …)` 呼叫原生主機（popup 頁面同樣擁有 `nativeMessaging` 權限），不再依賴背景 worker；`ping`、`launch` 兩顆按鈕都直接與原生主機通訊。 |
| 14 | 擴充功能 popup 移除長提示，加入常駐「啟動 DL8」按鈕 | `popup.html` 移除「也可以在連結上按右鍵…」提示段落；`popup.js` 的「啟動 DL8」按鈕改為永遠顯示，按下送 `launch-host` → 原生主機 `action:"launch"`，會啟動 `dl8.exe` 或把已隱藏到系統匣的主視窗還原到前景。 |
| 13 | 完成通知按下去沒反應 | 托盤回呼原本只處理滑鼠事件，忽略 `NIN_BALLOONUSERCLICK`（0x0405）。`on_tray_event` 現在處理 `NIN_BALLOONUSERCLICK`、`NIN_SELECT`、`NIN_KEYSELECT`，按下通知會把主視窗帶回前景（`WM_APP_SHOW_MAIN`）；E2E `s10_tray` 新增通知點擊還原視窗檢查。 |
| 12 | 工作列／系統匣看不到 DL8，但擴充功能 popup 說已連線 | 原因：DL8 主程式當時沒有在執行，而舊 `ping` 只檢查原生主機（`dl8-nmhost.exe`）是否存在。`ping` 現在回傳 `running`（`Dl8MainWindow` 是否存在）；popup 會區分「主機正常但 DL8 未啟動」並顯示「啟動 DL8 主程式」按鈕（原生主機新增 `action:"launch"`，啟動時把 stdio 接到 NUL 避免持有 Chrome 管道）。 |
| 11 | 防爆閘要加 option | 選項→整合新增「啟用防爆閘（異常大量下載時暫停 Chrome 攔截與自動新增）」核取方塊，存入 `HKCU\Software\DL8\Settings\ChromeBurstGuard`（預設 1）。取消勾選後：Chrome 擴充功能不再因 10 秒 6 次而自動停用（透過原生主機 `action:"config"` 讀取設定），DL8 端也不再套用 10 秒 20 項上限；Chrome 歷史重播過濾永遠保持啟用。 |
| 10 | Chrome 啟動重播下載歷史導致 DL8 被灌爆 | 過濾 Chrome `onCreated` 的歷史重播（只收 `state === "in_progress"`、`startTime` 新於 worker 啟動、1 分鐘內）；擴充功能 10 秒 6 次即自動停用攔截，DL8 端再加 10 秒 20 項防爆閘。詳見「Chrome 整合」 |
| 9 | 關閉到系統匣也要對應 Alt+F4 | 移除 `Alt+F4 → CMD_EXIT` 加速鍵，Alt+F4 改由系統產生 `SC_CLOSE → WM_CLOSE`，與關閉按鈕同樣在勾選「關閉主視窗時最小化到系統匣」時隱藏到系統匣；「檔案 → 結束」（及系統匣選單「結束」）仍走 `CMD_EXIT` 真正結束。選單文字移除 Alt+F4 標示。 |
| 8 | 懸浮窗「拖放連結到此」用不了 | 原因：`DragAcceptFiles`／`WM_DROPFILES` 只收檔案（`CF_HDROP`），從 Chrome 拖連結是 OLE 文字／URL 資料物件。新增 `src/ole_drop.rs`（`IDropTarget`），主視窗與懸浮窗都註冊 `RegisterDragDrop`，支援 `text/uri-list`、`UniformResourceLocatorW`、`text/x-moz-url`、`CF_UNICODETEXT`、`CF_TEXT`、HTML `href`／`src` 與 `CF_HDROP`；Drop 以 `WM_APP_EXTERNAL` 非同步處理。另修復 `FloatX/FloatY = -1` 被存成 0，導致懸浮窗在重開後跳到左上角的問題 |

---

## 功能總覽

### 下載引擎（aria2 1.37.0）
- 程式自行在背景執行緒 spawn `aria2c.exe`（`--enable-rpc=true --rpc-listen-all=false --rpc-listen-port=<埠> --rpc-secret=<每次啟動隨機 token> --stop-with-process=<GUI PID> --continue=true --dir=<預設下載夾> --file-allocation=<設定> --summary-interval=0 --quiet=true --save-session=<session檔> --save-session-interval=30`），並依設定帶入 `--max-concurrent-downloads`、`--max-connection-per-server`、`--split`、`--min-split-size`、`--max-overall-download-limit`、`--max-tries`、`--timeout`、Proxy（`--all-proxy*`）、BT（`--enable-dht`、`--bt-enable-lpd`、`--enable-peer-exchange`、`--bt-max-peers`、`--listen-port`、`--seed-ratio`、`--seed-time`、`--bt-save-metadata`、`--bt-load-saved-metadata`、`--follow-torrent`）與「額外 aria2 參數」。
- **Session 檔驗證**：`--input-file` 與 `--save-session` 指向同一個 `session.aria2`（啟動前先建立空檔）；重開後 GID、各選項（含 `pause=true`）與續傳進度都保留。
- RPC 方法：`aria2.getVersion`、`aria2.addUri`、`aria2.addTorrent`、`aria2.addMetalink`、`aria2.tellStatus`、`aria2.tellActive`、`aria2.tellWaiting`、`aria2.tellStopped`、`aria2.getGlobalStat`、`aria2.getGlobalOption`、`aria2.pause`／`aria2.forcePause`、`aria2.unpause`、`aria2.pauseAll`、`aria2.unpauseAll`、`aria2.remove`／`aria2.forceRemove`、`aria2.changeOption`、`aria2.changeGlobalOption`、`aria2.saveSession`、`aria2.purgeDownloadResult`、`aria2.removeDownloadResult`、`aria2.shutdown`／`aria2.forceShutdown`。
- **執行緒模型**：UI 執行緒只跑 Win32 message loop；RPC、程序管理、輪詢（每 750 ms 一次）都在背景 worker thread，命令以 mpsc 送入、結果放進共享佇列後 `PostMessage(hwnd, WM_APP_WORKER)` 通知 UI。任何 RPC 都不會阻塞 UI。
- **aria2 啟動失敗／中途死亡**：狀態列紅點＋本地化訊息；中途死亡會自動重啟一次並重新載入 session（30 秒穩定後重置重啟額度）；找不到 `aria2c.exe` 時顯示本地化說明對話框（尋找順序：自訂路徑 → `dl8.exe` 同資料夾 → `PATH`）。
- **正常結束**：先 `saveSession`，呼叫 `aria2.shutdown` 並等待 aria2 優雅退出（aria2 1.37 約需 4 秒；最多等 6.8 秒），逾時才強制終止；E2E 確認不留下孤兒 `aria2c.exe`。
- **狀態與欄位**：`gid`、`status`、`totalLength`、`completedLength`、`downloadSpeed`、`connections`、`numPieces`、`pieceLength`、`bitfield`、`files[0].path`、`files[0].uris`、`errorCode`、`errorMessage`、`followedBy`、`following`、`belongsTo`、`infoHash`、`bittorrent.name` 都會解析。
- **magnet／torrent 中繼資料**：`followedBy` 會把任務的 GID 更新為真正下載的 GID（UI 上的任務 ID 不變、不重複列出中繼資料容器）；顯示名稱由 `[METADATA]…`／`dn` 更新為真實檔名；`belongsTo` 子下載會被忽略。任務也會記住 `meta_gid` 與 `source_b64`（`.torrent`／`.metalink` 內容），session 遺失時可重新加入。
- **BT 做種**：aria2 回報 `seeder=true` 且 100% 完成時，UI 視為「已完成」（背景仍可繼續做種，直到比例／時間到期或從清單移除）。
- **錯誤碼本地化**：1–32 完整對照表（3 找不到資源、5 速度過慢、6 網路問題、8 不支援續傳、9 磁碟空間不足、12/13 檔案已存在或無法續傳、16 無法建立檔案、17 檔案 I/O、18 無法建立目錄、19 DNS 解析失敗、22 HTTP 回應錯誤、23 重新導向過多、24 HTTP 認證失敗、26/27 torrent／magnet 錯誤、28 選項錯誤、30 RPC 錯誤、32 校驗失敗…）；未知碼或 errorCode 1 會顯示 aria2 的 `errorMessage`（其中 “Network problem…”／timeout 會轉成本地化的網路問題／逾時訊息）。

### 介面（經典三窗格版面，預設 1100×700 邏輯 px，依 DPI 縮放，150% DPI 實測）
- **選單**：
  - 檔案：新增下載… (Ctrl+N)、從剪貼簿新增 (Ctrl+V)、匯入 URL 清單文字檔…、結束（真正結束；Alt+F4 則與關閉按鈕相同，遵守關閉到系統匣）
  - 編輯：全選 (Ctrl+A)、複製網址 (Ctrl+C)、複製檔案路徑、貼上並新增
  - 檢視：分類樹、詳細資訊面板、懸浮窗、系統匣圖示（可勾選開關）、重新整理 (F5)
  - 下載：開始／繼續、暫停、全部開始、全部暫停、刪除… (Del)、從清單移除、重新下載、開啟檔案、開啟資料夾、內容 (Enter)
  - 工具：選項…、速度限制（不限／128／256／512 KB/s／1 MB/s／自訂…）、aria2 日誌
  - 說明：關於 DL8
- **工具列**：大圖示＋文字按鈕「新增下載、開始/繼續、暫停、全部開始、全部暫停、刪除｜開啟資料夾、選項」，依選取狀態啟用／停用；圖示由新版 `gen_icons.py` 產生，100%／150%／200% DPI 都有精確尺寸點陣圖。
- **左側分類樹**：下載狀態（全部下載、正在下載［含等待］、已完成、已暫停、錯誤）＋檔案分類（影片、音樂、圖片、文件、壓縮檔、軟體、其他），各顯示 `(數量)`，點選即篩選；與右側清單之間、清單與詳細資訊面板之間都有可拖曳 splitter（比例會記住）。
- **下載清單**（`SysListView32`，`LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER | LVS_EX_INFOTIP`，可多選、可排序）：
  - 12 欄：檔名、大小、已完成、進度、速度、剩餘時間、狀態、連線、分類、儲存路徑、網址、完成時間（可拖曳欄寬並記住；點標題排序，輪詢更新不重排、不讓選取跳動）。
  - 「進度」欄用 `NM_CUSTOMDRAW` 自繪進度條＋百分比；「狀態」欄依狀態上色；列高 27 邏輯 px；字型 Microsoft JhengHei UI 9pt。
  - 雙擊：已完成項目依選項開啟檔案／開啟資料夾／顯示內容；未完成項目開啟「內容」對話框。
  - 右鍵選單：開始／繼續、暫停、刪除…、從清單移除、重新下載、開啟檔案、開啟資料夾、複製網址、**複製檔案路徑**、內容（依選取狀態啟用）。「複製檔案路徑」會把選取任務的完整Windows路徑（反斜線）複製到剪貼簿，多選時一行一個，狀態列顯示「已複製 N 個檔案路徑。」
- **詳細資訊面板**：檔名、網址、儲存路徑、大小、已完成、進度、速度、平均速度、連線數、分片數、狀態、GID、錯誤訊息＋分片圖方格（由 `bitfield` 畫出已下載綠／下載中橘／未下載藍灰；40×8 格聚合，無 bitfield 時以下載百分比近似）。
- **狀態列**：就緒訊息／最近操作、下載中 N、已完成 N、總速度、限速（點擊可叫出速度限制快選單）、aria2 連線狀態（綠點＋版本 `aria2 1.37.0`／紅點＋本地化錯誤；點擊開啟 aria2 日誌）。狀態列文字以常駐緩衝區保存（`SB_SETTEXTW` 不複製字串）。
- **懸浮窗**：`WS_POPUP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW`，藍色小面板顯示「DL8」、總速度、下載中／已完成數量、拖放提示；可拖曳並記住位置；單擊／雙擊叫出主視窗；右鍵選單（顯示主視窗、新增下載…、全部開始、全部暫停、隱藏懸浮窗）；`DragAcceptFiles` 接受拖放。
- **系統匣圖示**（`Shell_NotifyIconW`）：雙擊還原主視窗；右鍵選單（顯示主視窗、新增下載…、全部開始、全部暫停、速度限制 ▸、結束）；tooltip 顯示總速度與數量；完成時可跳氣球通知，**點擊通知會把主視窗帶回前景**。
- **標題列**：下載中時顯示「DL8 — 下載中 N · 速度」。

### 對話框
1. **新增下載**（模態，分頁：基本／進階／鏡像）：URL 多行編輯＋「從剪貼簿貼上」「清除」、儲存資料夾＋瀏覽、另存檔名（選填）、分類（自動／7 類）、分割數、每伺服器連線數、開始下載（預設勾選）；進階：Referer、User-Agent、Cookie、HTTP 使用者／密碼、速度限制 KB/s、校驗（無／SHA-256／SHA-1／MD5＋值）；鏡像：額外鏡像 URL（一行一個）。footer：確定、取消；URL 為空時確定停用（`EN_CHANGE` 即時更新）；驗證失敗顯示本地化訊息且不關閉。`.torrent`／`.metalink` 以 base64 走 `addTorrent`／`addMetalink`，magnet 走 `addUri`。
2. **選項**（模態，`SysTabControl32` 六分頁；footer 由左至右：**確定、取消、套用**；確定＝套用並關閉、取消＝放棄未套用的變更、套用＝立即生效不關閉；驗證錯誤以本地化訊息顯示且不關閉）：
   - 一般：語言（繁中／English／简体中文／日本語，套用後整個 UI 即時切換）、預設下載資料夾、完成後開啟目的地資料夾、完成時顯示通知、有待完成任務時關閉前確認、監視剪貼簿、複製連結後直接開始下載、最小化到系統匣、關閉主視窗時最小化到系統匣。
   - 下載：同時下載數、每伺服器最大連線、預設分割數、最小分割大小 (MB)、全域最大下載速度 (KB/s)、自動重試次數、逾時、續傳、檔案配置（none／prealloc／trunc／falloc）、新增時顯示確認對話框。
   - 連線與 BT：Proxy（不使用／手動：HTTP 或 SOCKS5、主機、埠、帳號、密碼；**不支援 PAC 或系統 Proxy 自動偵測**）、BT 監聽埠、DHT、LPD、PEX、BT 最大 peers、做種比例、做種時間、完成後做種 (BT)。
   - 介面：顯示懸浮窗、懸浮窗置頂、顯示系統匣圖示、記住視窗與欄位、顯示詳細資訊面板、雙擊動作（開啟檔案／開啟資料夾／顯示內容）、重設欄寬。
   - 進階：aria2c 路徑＋瀏覽、RPC 埠（0=自動／固定 6800）、session 保存與還原、額外 aria2 參數、aria2 版本與狀態（重新檢查）。
   - **整合**：檔案關聯（`.torrent`、`.metalink`、`magnet:` 勾選後按「套用關聯」才寫入；可還原）＋ **Chrome 整合**（啟用勾選、擴充功能資料夾、開啟資料夾、狀態、安裝步驟；按套用／確定即註冊原生訊息主機並寫出擴充功能）。
   - 語言變更採「關閉並以新語言重開選項對話框」策略，所有標籤立即更新。
3. **內容／屬性**：完整任務資訊（16 列，列與列之間留 2 邏輯 px 間隙，滑鼠移過不再重疊閃爍）＋可修改速度限制、分割數、每伺服器連線數（確定後以 `aria2.changeOption` 即時套用；已完成／已移除任務唯讀）。**檔名、網址、儲存路徑、GID** 欄位右側各有「複製」按鈕可一鍵複製（儲存路徑複製為 Windows 反斜線格式）。
4. **關於 DL8**：程式圖示、版本、aria2 版本、建置時間（`build.rs` 產生 `BUILD_DATETIME`，格式 `%Y-%m-%d %H:%M:%S (UTC%:z)`，本地時間）、專案說明（無 FlashGet 字樣）、專案網址 `https://github.com/abbychau/DL8`、官網 `https://abbychau.github.io/DL8/`、授權與 aria2 GPL 注記。
5. 其他：刪除確認（可勾選「同時刪除已下載／未完成的檔案與 .aria2 控制檔」）、自訂速度限制、aria2 日誌檢視器（唯讀等寬字型＋開啟日誌資料夾）。

### 行為
- **新增來源**：新增下載對話框；剪貼簿監控（`AddClipboardFormatListener` + `WM_CLIPBOARDUPDATE`，含 URL 時依選項開啟對話框預填或直接開始；相同文字去重、非 URL 忽略、自己「複製網址」不重複觸發）；拖放連結或檔案到主視窗／懸浮窗（`IDropTarget` 接收瀏覽器拖出的連結文字，也接收 `CF_HDROP` 的 `.url`、`.torrent`、`.metalink`、`.txt` 清單）；命令列參數（`dl8.exe <url|magnet|.torrent|.metalink|.txt>`）；單一實例（named mutex；第二個實例以 `WM_COPYDATA` 非同步把參數交給第一個實例後立即結束）；Chrome 整合送來的 URL 走 `WM_COPYDATA` 的自動新增通道（不跳新增下載對話框，直接開始）。
- **佇列與控制**：開始／繼續（暫停中→`unpause`；錯誤→清除結果後重新加入）、暫停、刪除、從清單移除、重新下載（刪除既有檔案與 `.aria2` 後重新加入）、全部開始／全部暫停、多選批次操作；操作後立即更新 UI（樂觀回饋）並於下一個快照確認；完成任務不能暫停。
- **速度限制**：全域（`aria2.changeGlobalOption` 的 `max-overall-download-limit`，工具選單／狀態列點擊／系統匣選單都可切換，立即生效）與每任務（`max-download-limit`，新增下載對話框或內容對話框設定）。
- **完成行為**：更新狀態與清單、狀態列訊息、可選氣球通知、可選自動開啟資料夾（`explorer /select,"路徑"`）。
- **持久化**：`tasks.json` 於新增、狀態轉換、操作後立即原子寫回（tmp+rename），下載中每 2 秒存檔；程式被中途關閉也不遺失紀錄。重開後保留檔名、大小、路徑、URL／鏡像、分類（含手動覆寫）、建立／完成時間、錯誤訊息；未完成者透過 aria2 session＋`.aria2` 控制檔續傳；「從清單移除」的項目不再保留。
- **重新下載**：刪除輸出檔與 `.aria2` 後以相同選項重新加入（BT 多檔任務只刪除任務根目錄下的檔案）。
- **i18n**：預設繁體中文，支援 English／简体中文／日本語；所有選單、工具列、欄標題、狀態列、分類名、對話框、選項分頁、錯誤訊息、右鍵選單、系統匣與懸浮窗文字都經由 `i18n.rs` 的 `t()`／`tf()`；`TABLE` 共 **374 筆**四語翻譯。

### 檔案關聯
- 沿用 8-Zip 的可逆備份與 `UserChoice` 雜湊原則：在 `HKCU\Software\Classes` 註冊 `DL8.Torrent`、`DL8.Metalink`、`DL8.Magnet` 與 `Software\DL8\Capabilities`（含 `RegisteredApplications`）；套用時先把既有 class 預設值備份到 `Software\DL8\AssocBackup\<id>`，再寫入預設值與 `OpenWithProgids`，並以正確的 `UserChoice`（ProgId＋Hash，含 SID 與分鐘級時間戳）立即成為預設程式；取消勾選並套用時只還原／刪除 DL8 自己寫入的值，若 `UserChoice` 指向 DL8 才刪除該 key，絕不更動其他程式的登錄資料。

### Chrome 整合（新增）
- **選項位置**：工具 → 選項 →「整合」分頁 → 勾選「啟用 Chrome 整合（攔截 Chrome 下載並交給 DL8）」→ 按「套用」或「確定」。
- **按套用後做什麼**：
  1. 檢查 `dl8-nmhost.exe` 是否與 `dl8.exe` 同資料夾（找不到會顯示本地化錯誤，設定不寫入）。
  2. 把內嵌的 MV3 擴充功能寫到 `%LOCALAPPDATA%\DL8\chrome\extension\`（`manifest.json`、`background.js`、`popup.html`、`popup.js`、`icons\`）。
  3. 寫出原生訊息主機 manifest `%LOCALAPPDATA%\DL8\chrome\com.dl8.nmhost.json`（`path` 指向目前的 `dl8-nmhost.exe`，`allowed_origins` 只允許 `chrome-extension://oldiiegaabmngjnkeoekmepddfoklmdg/`）。
  4. 寫入 `HKCU\Software\Google\Chrome\NativeMessagingHosts\com.dl8.nmhost` 預設值為該 manifest 路徑。
  5. 儲存 `ChromeIntegration=1` 到 `HKCU\Software\DL8\Settings`。
- **擴充功能**（`chrome-extension/`，manifest 內嵌固定公鑰，所以擴充功能 ID 固定為 `oldiiegaabmngjnkeoekmepddfoklmdg`）：
  - `downloads.onCreated`：只攔截 `http:`／`https:`／`ftp:`；先取消 Chrome 的下載，再用 `chrome.runtime.sendNativeMessage("com.dl8.nmhost", {action:"add", url})` 交給 DL8；若主機回報失敗，會用 `chrome.downloads.download` 把下載還原回 Chrome（並用 15 秒 guard 避免無限攔截）。`blob:`、`data:`、`file:` 等仍由 Chrome 處理。
  - 右鍵選單：「使用 DL8 下載連結」（link）與「使用 DL8 下載媒體」（video／audio）。
  - Popup：可暫時停用攔截；有一顆常駐的 **「啟動 DL8」** 按鈕與「測試與 DL8 的連線」按鈕；兩者都由 popup 直接以 `chrome.runtime.sendNativeMessage` 呼叫原生主機（不經背景 service worker，避免舊 worker 快取造成 message port 關閉）。`launch`：沒開就啟動 `dl8.exe`，已開但隱藏到系統匣就還原並帶到前景；`ping` 回傳 `running` 表示主程式是否真的在執行。若原生主機正常但 DL8 未啟動，測試結果會如實顯示，不會再誤報成已連線到 DL8。popup 內不放置設定說明文字。
- **原生訊息主機** `dl8-nmhost.exe`（`src/bin/nmhost.rs`，Chrome 以 stdin/stdout 四 byte little-endian 長度前綴 JSON 啟動）：
  - 支援 `{"action":"ping"}` → `{"ok":true,"app":"DL8","version":"0.1.0","running":true/false,...}`（`running` 依主視窗是否存在）；`{"action":"launch"}`（啟動 `dl8.exe` 並等待主視窗，或將已存在但隱藏的主視窗 `ShowWindow(SW_RESTORE)`／`SetForegroundWindow` 還原到前景；stdio 接 NUL）；`{"action":"config"}`（回傳 `chrome_burst_guard`）；`{"action":"status"}`；`{"action":"add","url":"..."}`。
  - 用 `FindWindowW("Dl8MainWindow")` 找主視窗；若 DL8 沒開，會自動啟動同資料夾的 `dl8.exe` 並等待視窗出現（最多 8 秒），再以 `SendMessageTimeoutW(WM_COPYDATA, dwData=0x38444C32, ...)` 把 URL 交給 DL8。DL8 以非同步 `WM_APP_EXTERNAL` 處理，直接建立任務並開始下載（`handle_external_items_auto`），不彈新增下載對話框。
- **防止 Chrome 歷史下載重播（2027-01-01 修正）**：Chrome 啟動時會對「下載歷史」裡的舊項目重複觸發 `chrome.downloads.onCreated`（Chromium 長年 quirk）。擴充功能現在只攔截 `state === "in_progress"` 且 `startTime` 在服務工作執行個體啟動前 5 秒內／1 分鐘內的新下載；舊歷史項目直接忽略。另加 burst breaker（防爆閘，可在「選項 → 整合」取消勾選）：10 秒內超過 6 次新下載就自動暫停攔截（`enabled=false`）並把之後的下載留給 Chrome；DL8 端 `handle_external_items_auto` 也有 10 秒內最多 20 項的防爆閘。擴充功能透過原生主機 `action:"config"` 讀取 `ChromeBurstGuard` 設定，設為 0 時兩層上限都不套用（Chrome 歷史重播過濾仍保持啟用）。`node tests\test_extension.js` 以模擬 `chrome` API 驗證舊歷史被忽略、正常下載交給 DL8、防爆閘開啟時第 7 次爆發會暫停攔截、防爆閘關閉時仍可連續交給 DL8（舊歷史仍被忽略）。
- **關閉整合**：取消勾選並按套用／確定會刪除 `HKCU\Software\Google\Chrome\NativeMessagingHosts\com.dl8.nmhost`、manifest 與 `%LOCALAPPDATA%\DL8\chrome\`，並把 `ChromeIntegration` 設回 0；不會動到其他程式的登錄。
- **載入方式**：在 Chrome 開 `chrome://extensions/` → 開發者模式 → 載入未封裝項目 → 選擇 `%LOCALAPPDATA%\DL8\chrome\extension`（按選項裡的「開啟資料夾」可直接開啟）。此擴充功能未上架 Chrome Web Store。

---

## 截圖（150% DPI，3840×2160 桌面實際擷取）

| 畫面 | 截圖 |
|---|---|
| 主視窗（下載中：進度條、速度、剩餘時間、詳細資訊、分片圖） | ![主視窗](docs/main.png) |
| 主視窗（已完成） | ![已完成](docs/main-completed.png) |
| 主視窗（已暫停） | ![已暫停](docs/main-paused.png) |
| 主視窗（錯誤與本地化訊息） | ![錯誤](docs/main-error.png) |
| 主視窗（English） | ![English](docs/main-en.png) |
| 主視窗（简体中文） | ![简体中文](docs/main-zhcn.png) |
| 主視窗（日本語） | ![日本語](docs/main-ja.png) |
| 新增下載（基本） | ![新增下載](docs/add-download.png) |
| 新增下載（進階） | ![進階](docs/add-advanced.png) |
| 新增下載（鏡像） | ![鏡像](docs/add-mirrors.png) |
| 選項：一般 | ![選項](docs/options.png) |
| 選項：整合（檔案關聯＋Chrome 整合） | ![選項：整合](docs/options-integration.png) |
| 選項：English | ![選項 English](docs/options-en.png) |
| 選項：简体中文 | ![選項 简体中文](docs/options-zhcn.png) |
| 選項：日本語 | ![選項 日本語](docs/options-ja.png) |
| 內容／屬性 | ![內容](docs/properties.png) |
| 刪除確認 | ![刪除確認](docs/delete-confirm.png) |
| 右鍵內容選單（多選、排序後） | ![右鍵選單](docs/context-menu.png) |
| 懸浮窗 | ![懸浮窗](docs/floating.png) |
| 系統匣右鍵選單 | ![系統匣選單](docs/tray-menu.png) |
| 關於 DL8（含清楚圖示、專案與官網網址） | ![關於](docs/about.png) |
| BitTorrent 下載完成 | ![BT](docs/main-bt.png) |

官網 `https://abbychau.github.io/DL8/` 會從 `docs/` 自動複製這些截圖。官網的命名說明已改為「叫 DL8 是因為 8-Zip」（附 8-Zip 連結），功能區改用無卡片式的兩欄清單。

---

## 建置方式

需求：Windows 10/11 x64、Rust stable（`x86_64-pc-windows-msvc`；本機以 1.99.1 建置）、MSVC linker、Node.js（只為官網；本機 v24.14.0）、Python + Pillow（只為 `tools/gen_icons.py` 與 E2E）。

```powershell
cd C:\Users\abbym\Desktop\8-dl
cargo check --message-format short
cargo test
cargo build --release
copy target\release\dl8.exe dist\dl8.exe
copy target\release\dl8-nmhost.exe dist\dl8-nmhost.exe
# dist\aria2c.exe 已隨專案附上（third_party\aria2\aria2c.exe 複製而來）
```

- `build.rs` 以 `embed-resource` 嵌入 `assets\dl8.rc`（圖示、manifest：PerMonitorV2 DPI awareness、Common Controls v6、UTF-8 active code page、asInvoker）並產生 `BUILD_DATETIME` 環境變數。
- 圖示由 `tools\gen_icons.py` 產生：`assets\app.ico`、`assets\icons\*.ico`、`assets\brand\*`（含 Chrome 擴充功能用的 16／48／128 PNG）；`chrome-extension\manifest.json` 內嵌固定公鑰。
- 官網（`web\`）：

```powershell
cd web
npm install
npm run build      # 產生 web/dist（index.html、app.css、app.js、assets/brand、assets/shots）
npm run serve      # 預覽 http://127.0.0.1:4173/
```

### 交付物

| 檔案 | 大小 | SHA-256 |
|---|---|---|
| `dist\dl8.exe` | 2,265,088 bytes | `6760B5C7445DE381E9EF898BE9B070D53E28C393D84CF0BA0DF95FDFC645EFA3` |
| `dist\dl8-nmhost.exe` | 926,720 bytes | `E083A23479CDE184CB0E8DE21C730B569E4AA5A7CB78DEBDDEA0EC9B7DC1B693` |
| `dist\aria2c.exe` | 5,649,408 bytes | `BE2099C214F63A3CB4954B09A0BECD6E2E34660B886D4C898D260FEBFE9D70C2` |
| `release\DL8-0.1.0-win64.zip` | 4,600,343 bytes | `5EB63E79489AAB44D7B8B3ED00A43DDCBF1ADB802A71CF7754B3829A131084FA` |
| `release\DL8-chrome-extension-1.0.0.zip` | 13,978 bytes | `FAE456743E647698C2D5FCC795FCD2F457EBE390056F425684613B9265A09520` |

- 本輪最終建置時間：`2027-01-02 17:59:50 (UTC+09:00)`（顯示在「關於 DL8」與官網下載區）。
- Release 資產：`DL8-0.1.0-win64.zip`、`dl8.exe`、`dl8-nmhost.exe`、`aria2c.exe`、`DL8-chrome-extension-1.0.0.zip`（tag `v0.1.0`）。

### aria2 版本與授權
- 版本：**aria2 1.37.0**（官方 Windows 64-bit build 1：`aria2-1.37.0-win-64bit-build1.zip` 內的 `aria2c.exe`），來源：<https://github.com/aria2/aria2/releases/tag/release-1.37.0>（`--version` 輸出 `aria2 version 1.37.0`）。
- 授權：aria2 為 **GPLv2+**（`third_party\aria2\COPYING`、`AUTHORS` 隨專案附上）；DL8 以獨立執行檔形式透過 JSON-RPC 呼叫 `aria2c.exe`，`dist\` 與 release ZIP 一併散布未修改的 `aria2c.exe`。DL8 自身程式碼為 MIT License（`LICENSE`）。

---

## 架構與模組

```
src/
  main.rs         進入點（windows subsystem）、模組宣告、BUILD_DATETIME 測試
  app.rs          主視窗：AppState、run()、單一實例、選單／快捷鍵、工具列、分類樹、清單（自繪）、自訂繪製、
                  狀態列、系統匣、懸浮窗管理、版面與 splitter、worker 事件處理、WM_* 訊息與對話框 glue、
                  Chrome 整合啟動同步、WM_COPYDATA 一般／自動新增通道
  actions.rs      命令分派：新增下載、剪貼簿、外部輸入展開（url/txt/torrent）、Chrome 自動新增、
                  重試／重新加入、刪除／移除、內容、速度限制、右鍵選單、系統匣選單
  aria2.rs        aria2 JSON-RPC 型別（serde）、請求／回應解析、錯誤碼對照、bitfield 解碼與分片狀態、
                  TaskOptions → aria2 options、RpcClient（ureq blocking，僅本機）
  worker.rs       背景 worker thread：aria2c 啟動／重啟／關閉（含優雅關機等待）、session 檔、輪詢、命令處理、事件佇列
  task.rs         Task／TaskStatus／Category／Filter、格式化（大小、速度、剩餘時間）、URL 驗證、分類、
                  快照合併（followedBy、GID／URL／路徑比對、匯入未知下載、missing 偵測）、持久化、排序
  settings.rs     Settings（預設值、sanitize、登錄檔讀寫）、視窗位置、檔案關聯（UserChoice hash、備份／還原）、
                  登錄輔助 Key（pub(crate) 供 chrome.rs 使用）、FloatX/FloatY 的 -1 預設值往返
  ole_drop.rs     OLE IDropTarget（REGISTER/REVOKE）：解析瀏覽器拖放的連結（text/uri-list、URLW、moz-url、
                  CF_UNICODETEXT、HTML）與 CF_HDROP，Drop 時排入 WM_APP_EXTERNAL
  chrome.rs       Chrome 整合：內嵌擴充功能檔案、寫出 manifest／extension、註冊／移除
                  HKCU\Software\Google\Chrome\NativeMessagingHosts\com.dl8.nmhost、狀態查詢、開啟資料夾
  i18n.rs         Lang、t()/tf()、TABLE（374 筆 × 4 語）、字面掃描與動態 key 測試
  dialogs.rs      新增下載、刪除確認、自訂限速、關於（DL8 圖示與連結）、內容／屬性、日誌檢視器
  options_dlg.rs  選項對話框（六分頁、套用／取消／確定、重新開啟以切換語言、驗證、重設、Chrome 整合控制項）
  shell.rs        剪貼簿讀寫、IFileOpenDialog 選檔／選資料夾、ShellExecute、explorer /select、文字檔讀取
  commands.rs     命令 ID、控制項 ID、WM_APP_* 訊息
  util.rs         UTF-16 轉換、DPI 縮放、時間
  bin/
    nmhost.rs     Chrome 原生訊息主機（獨立 bin dl8-nmhost.exe）：framed JSON stdin/stdout、WM_COPYDATA 轉交、
                  自動啟動 dl8.exe
  ui/
    theme.rs      DPI 縮放、GDI 字型（Microsoft JhengHei UI / Consolas）、fill_rect、draw_text_flags
    widgets.rs    通用控制項建立、DialogUi（邏輯 px 版面、WM_CTLCOLOR、頁籤底色取樣）、
    icons.rs      資源圖示載入、ImageList 建立
    details.rs    詳細資訊面板自繪（文字欄位＋分片圖方格）
    floatwnd.rs   懸浮窗（自繪、拖曳、右鍵選單、WM_DROPFILES）
    tray.rs       Shell_NotifyIconW 包裝（add/update/modify/remove/balloon）
chrome-extension/ Chrome MV3 擴充功能原始碼（manifest.json、background.js、popup.html、popup.js、icons/）
web/              官網原始碼（Tailwind CSS 4 + daisyUI 5）與建置輸出 web/dist
tests/
  e2e.py          端對端實測驅動（真實操作 release exe，161 項檢查）
  e2e_results.txt 最近一次完整 E2E 執行輸出
  screens.py      文件截圖擷取
tools/
  gen_icons.py    清楚平面風格圖示產生器（多尺寸 ICO + brand PNG）
  testserver.py   本機測試 HTTP 伺服器（支援 Range、限速、404、Range 記錄）
  testenv.py      測試資料與伺服器管理
  ui.py           Win32 自動化小工具（跨行程讀取 ListView／TreeView／StatusBar 文字）
  shot.py         視窗截圖工具
assets/           app.ico、icons/*.ico、brand/*、dl8.rc、dl8.manifest
third_party/aria2/ aria2c.exe、COPYING、AUTHORS
dist/              dl8.exe、dl8-nmhost.exe、aria2c.exe
release/          DL8-0.1.0-win64.zip、DL8-chrome-extension-1.0.0.zip、解壓目錄
docs/             23 張截圖 PNG
```

### 設定登錄值（`HKCU\Software\DL8\Settings`）
`Language`、`DefaultDir`、`MonitorClipboard`、`ClipboardAutoStart`、`OpenFolderOnComplete`、`NotifyOnComplete`、`MinimizeToTray`、`CloseToTray`、`ShowTrayIcon`、`ConfirmExitActive`、`MaxConcurrent`、`MaxConnPerServer`、`DefaultSplit`、`MinSplitSizeMB`、`MaxOverallLimitKB`、`MaxRetries`、`TimeoutSecs`、`Resume`、`FileAllocation`、`ShowAddDialog`、`ProxyMode`、`ProxyHost`、`ProxyPort`、`ProxyUser`、`ProxyPass`、`BtListenPort`、`BtDht`、`BtLpd`、`BtPex`、`BtMaxPeers`、`SeedRatio`、`SeedTimeMin`、`SeedAfterComplete`、`ShowTree`、`ShowFloat`、`FloatTopmost`、`RememberWindow`、`DblclickAction`、`ShowDetails`、`Aria2Path`、`RpcPort`、`SessionRestore`、`ExtraArgs`、**`ChromeIntegration`**、**`ChromeBurstGuard`**、`WindowPlacement`、`TreeWidth`、`DetailsHeight`、`SortCol`（儲存為 col+1，讓 -1 可往返）、`SortAsc`、`FloatX`、`FloatY`、`ColWidths`。

Chrome 整合另寫入（不屬於 Settings key）：`HKCU\Software\Google\Chrome\NativeMessagingHosts\com.dl8.nmhost`（預設值＝manifest 路徑）。

---

## 選項預設值

| 選項 | 預設 | 選項 | 預設 |
|---|---|---|---|
| 語言 | 系統 UI 語言（非中／日／英則繁中） | 同時下載數 | 5（1–16） |
| 監視剪貼簿 | 開 | 每伺服器最大連線 | 4（1–16） |
| 複製連結後直接開始 | 關（先開新增下載對話框） | 預設分割數 | 4（1–16） |
| 完成後開啟目的地資料夾 | 關 | 最小分割大小 | 1 MB（1–16） |
| 完成時顯示通知 | 開 | 全域最大下載速度 | 0（不限） |
| 有待完成任務時關閉前確認 | 開 | 自動重試次數 | 5（1–100） |
| 最小化到系統匣／關閉到系統匣 | 關／關 | 逾時 | 60 秒（1–600） |
| 顯示懸浮窗／置頂 | 開／開 | 續傳 | 開 |
| 顯示系統匣圖示 | 開 | 檔案配置 | none |
| 記住視窗與欄位 | 開 | 新增時顯示確認對話框 | 開 |
| 顯示詳細資訊面板 | 開 | Proxy | 不使用 |
| 雙擊動作 | 開啟檔案 | BT 監聽埠 | 0（自動） |
| aria2c 路徑 | 空（同資料夾→PATH） | DHT／LPD／PEX | 開／開／開 |
| RPC 埠 | 0（自動） | BT 最大 peers | 60（1–500） |
| session 保存與還原 | 開 | 做種比例／時間 | 1.0／0 分鐘（0=不限） |
| 額外 aria2 參數 | 空 | 完成後做種（BT） | 開 |
| **Chrome 整合** | **關** | 擴充功能 ID（固定） | `oldiiegaabmngjnkeoekmepddfoklmdg` |
| **Chrome 防爆閘** | **開**（可在選項→整合取消） | | |

---

## 快捷鍵

| 按鍵 | 功能 |
|---|---|
| Ctrl+N | 新增下載 |
| Ctrl+V | 從剪貼簿新增（焦點不在文字輸入時） |
| Ctrl+A | 全選清單 |
| Ctrl+C | 複製選取任務的網址 |
| F5 | 重新整理 |
| Delete | 刪除選取任務（開啟確認對話框） |
| Enter | 內容／屬性 |
| Alt+F4 | 與視窗關閉按鈕相同：勾選「關閉主視窗時最小化到系統匣」時隱藏到系統匣；否則結束（有待完成任務時先確認） |
| 檔案 → 結束 | 真正結束程式與 aria2c.exe（不受關閉到系統匣影響） |

（在文字輸入控制項中，快捷鍵會停用，Delete／Ctrl+A／Ctrl+V 維持正常編輯行為。）

---

## 測試與驗收

### 單元測試（`cargo test`：41 passed, 0 failed；另有 `node tests\test_extension.js` 通過）
- `i18n`：TABLE 四語完整性（無空字串、無重複 key、`{}` 佔位符數量一致）、四語查表與 `tf()` 格式化、**掃描所有原始檔**（含 `chrome.rs`、`bin/nmhost.rs` 等）中每個 `t("…")`／`tf("…")` 字面值都存在於 TABLE、動態 key（分類名、狀態名、aria2 錯誤碼 1–32、檔案關聯標籤、分類樹根標題）都有翻譯。
- `ole_drop`：`text/uri-list` 忽略註解與非 URL 行、`magnet:` 與 BOM／尖括號清理、UTF-16 解碼遇 NUL 停止、HTML `href`／`src` 與 `&amp;` 還原。
- `task`：大小／速度／剩餘時間／限速格式化、分類覆蓋 7 類與大小寫／邊界、URL 驗證、數值範圍與校驗值驗證、`apply_status` 欄位與名稱（`[METADATA]` 不覆蓋顯示名稱）、BT `seeder` 視為完成、`followedBy` 中繼資料 GID 追蹤、URL／路徑比對與匯入未知下載、missing 偵測、篩選計數與排序、TaskStore 序列化往返。
- `aria2`：JSON-RPC 請求框架（token 第一參數）、回應／錯誤解析、狀態欄位解析、bitfield MSB-first 解碼與超出位數、三分片狀態、錯誤碼對應＋網路錯誤碼 1 轉本地化、`TaskOptions` → aria2 options 名稱與 `changeOption` 對照、檔名／magnet 名稱解析。
- `settings`：預設值與 sanitize 邊界、Proxy URL、檔案關聯項目、**UserChoice 雜湊已知向量**（8-Zip 驗證過的兩組向量）。
- `worker`：`--extra-args` 引號切割、`build_args` 完整必要參數與 session `--input-file` 開關、Proxy／關閉做種／額外參數、`launch_key` 比較、自由埠與隨機 token。
- `main`：`BUILD_DATETIME` 格式。

### 端對端實測（release 檔案 `dist\dl8.exe`）
本次 Alt+F4 修正後只跑相關的 `python tests\e2e.py --suite shell`（s10_tray＋s13_about）→ **22 passed, 0 failed**；先前的 Chrome 整合與拖放（s12–s14）也以 `--suite integrations` 通過 39 項。測試結果摘要見 `tests\e2e_results.txt`。測試驅動另含 s1–s11 共 135 項下載／續傳／限速／錯誤／剪貼簿／命令列／UI／四語／BT 回歸檢查（前一版完整通過 161 項）；依使用者要求，本輪不再重跑與拖放無關的大量回歸。
測試以 Python（ctypes + 真實滑鼠點擊／鍵盤事件）操作真正的 exe，使用 `tools\testserver.py` 啟兩個本機伺服器（8799 不限速、8798 每連線 600 KB/s；支援 Range、404、Range 記錄）。

重跑並保留乾淨 UTF-8 輸出（Windows PowerShell 的 `>` 會把原生輸出轉成 UTF-16 並破壞中文，建議用 Python 重新導向）：

```powershell
# E2E 已分拆成 suite：只跑和本次改動相關的 suite，不要每次跑全部
python tests\e2e_drag.py                # 只跑瀏覽器連結拖放（s14，最快）
python tests\e2e_integrations.py        # Chrome 整合 + About + 拖放（s12–s14）
python tests\e2e.py --suite download    # 下載引擎（s1–s5）
python tests\e2e.py --suite input       # 剪貼簿／命令列（s6–s7）
python tests\e2e.py --suite ui          # 清單／選項／四語（s8–s9）
python tests\e2e.py --suite shell       # 系統匣／懸浮窗／About（s10、s13）
python tests\e2e.py --suite bt          # BitTorrent（s11）
python tests\e2e.py --suite chrome      # Chrome 整合（s12）
python tests\e2e.py --all               # 全部（僅 release 前執行）
# 直接指定情境也可以： python tests\e2e.py s14_drag_link
# 保留乾淨 UTF-8 輸出： python -c "import subprocess,sys; f=open('tests/e2e_results.txt','wb'); sys.exit(subprocess.run([sys.executable,'tests/e2e_integrations.py'],stdout=f,stderr=subprocess.STDOUT).returncode)"
```

1. **下載 20 MB**：`s1_download` — 清單即時更新（大小 20.0 MB、已完成 bytes、進度 27.5%→…→100%、速度 2.3–2.4 MB/s、剩餘時間、4 連線、狀態、完成時間、分類「其他」）、下載完成後 SHA-256 與來源一致、`.aria2` 控制檔已移除、狀態列「已完成 1」「總速度 0 B/s」、aria2c 子程序存在。✔
2. **暫停→繼續；關閉→重開續傳**：`s2_pause_resume`（暫停即時回饋、暫停期間 bytes 不成長、速度歸零、繼續後完成且 SHA-256 一致）、`s3_restart`（下載 27.5% 時結束程式：無殘留 aria2c、tasks.json 保留 5.5 MB 進度、session.aria2 非空；重開後清單仍在且保留已下載 bytes，伺服器記錄顯示只以 Range 續傳剩餘區段而非重新下載，最終 SHA-256 一致）。✔
3. **分割／多連線與限速**：`s1` 實測 `connections=4`；`s4_speed` — 全域 128 KB/s 下載 2 MB 平均 82–108 KB/s（遠低於不限速的 <0.1 s 完成）；256 KB/s 開始、下載中改「不限」後 2.4 s 內完成（即時生效）；每任務 256 KB/s 傳輸 7.5 s（≈273 KB/s 上限內）且 `max_download_limit=262144` 寫入任務選項。✔
4. **錯誤與重試**：`s5_error` — 404 → 「錯誤: 找不到資源（HTTP 404 或檔案不存在）」；連線被拒 → 「錯誤: 網路問題（無法連線或連線中斷）」；伺服器檔案補上後按「開始／繼續」重試成功、SHA-256 一致。✔
5. **剪貼簿／命令列／單一實例**：`s6_clipboard`（複製 URL 開啟新增下載並預填、相同文字不重複觸發、非 URL 忽略、開啟「直接開始」後複製即自動下載且不開對話框、自己「複製網址」不再觸發監控）；`s7_cli`（第二實例即刻結束並以 `WM_COPYDATA` 讓第一實例開啟預填對話框、下載完成且 SHA-256 一致；以命令列 URL＋`.txt` 清單啟動時自動展開並全部下載成功）。✔
6. **系統匣／懸浮窗／結束**：`s10_tray`（懸浮窗存在、選項啟用最小化與關閉到系統匣、最小化後視窗隱藏且程序與 aria2c 存活、系統匣雙擊還原、關閉鍵隱藏、點擊懸浮窗還原主視窗、**Alt+F4 隱藏到系統匣且程序與 aria2c 存活、無確認框、系統匣雙擊可還原**、系統匣右鍵選單開啟與關閉、關閉到系統匣後模擬 `NIN_BALLOONUSERCLICK`（通知點擊）可還原主視窗、有待完成任務時按「檔案 → 結束」出現確認框且選「否」不離開、按「是」後程式與 aria2c 子程序完全結束無孤兒）。✔
7. **分類／篩選／排序／多選／右鍵／刪除**：`s8_ui` — 分類樹 7 類與 5 種狀態計數和 tasks.json／篩選後列數一致、每列「分類」欄與樹節點相符；點欄位標題升冪／降冪排序、輪詢期間選取不跳動；Ctrl+多選 2 列；右鍵選單開啟；新增時取消「開始下載」→ 已暫停；雙擊未完成列開啟「內容」、修改速度限制 128 KB/s 後寫入任務選項；「開啟資料夾」無錯誤；「從清單移除」只移除紀錄（檔案保留）；刪除確認框（取消不刪）；不勾選檔案→只移除紀錄；勾選→檔案一併刪除；已暫停任務（含 `.aria2`）勾選刪除後檔案與控制檔皆消失。✔
8. **四語切換與選項行為**：`s9_options_i18n` — 選項對話框「套用」切換 English／简体中文／日本語／繁體中文，對話框以新語言重開（標題 Options／选项／オプション／選項），主視窗分類樹根、清單欄位、狀態列與工具列／選單即時更新；輸入「同時下載數 0」按套用顯示本地化驗證訊息且對話框不關閉、設定不變；合法值 7 按確定關閉並寫入登錄檔，重開程式後仍為 7；「套用」不關閉、「取消」放棄未套用變更；重設所有設定恢復預設。✔
9. **BitTorrent**：`s11_bt` — 測試內建極簡 HTTP tracker（回傳本機 aria2c seeder 127.0.0.1:51413），`aria2c.exe` 以 `--seed-time` 做種 `bt_sample.bin`（320 KB，20 塊）；DL8 以新增下載對話框輸入本機 `.torrent` 路徑（base64 → `aria2.addTorrent`）下載完成、SHA-256 一致、`source="Torrent"` 與 `source_b64` 保留；再以 `magnet:?xt=urn:btih:…&dn=MagnetName&tr=…` 下載，metadata GID 經 `followedBy` 轉為真實 GID（`meta_gid` 與 `gid` 不同）、顯示名稱由 dn 更新為 `bt_sample.bin`、下載完成且 SHA-256 一致。✔
10. **Chrome 整合**：`s12_chrome` — 整合分頁預設未啟用、勾選後狀態提示待套用、按套用後對話框保持開啟且登錄檔 `ChromeIntegration=1`、`HKCU\Software\Google\Chrome\NativeMessagingHosts\com.dl8.nmhost` 指向 `%LOCALAPPDATA%\DL8\chrome\com.dl8.nmhost.json`、manifest 的 `path` 指向 `dist\dl8-nmhost.exe`、`allowed_origins` 為固定擴充功能 ID、擴充功能 5 個檔案與 icons 已寫出、MV3 manifest 含 downloads 與 nativeMessaging 權限、狀態標籤顯示已註冊與 ID、取消勾選後按取消不影響已套用狀態、`dl8-nmhost.exe` 以 Chrome framed JSON 協議 ping 回傳 DL8 0.1.0、送出 `add` 後 DL8 不開新增對話框直接下載 2 MB 且 SHA-256 一致；重新開啟選項取消勾選並套用後登錄檔、manifest 與擴充功能資料夾全部移除、狀態回到未啟用。✔
11. **關於 DL8**：`s13_about` — 主視窗標題以 DL8 開頭、關於對話框標題「關於 DL8」、child text 含 `https://github.com/abbychau/DL8` 與 `https://abbychau.github.io/DL8/`、不含 FlashGet 字樣、含 DL8 與版本。✔
12. **Chrome 連結拖放（「拖放連結到此」修正）**：`s14_drag_link` — 以真實 Chrome（獨立暫存設定檔）開啟全頁連結測試頁，用實際滑鼠拖曳到懸浮窗與主視窗：兩者都開啟「新增下載」對話框並預填 `http://127.0.0.1:8799/file2m.bin`，取消後不殘留任務；另確認懸浮窗在選項儲存／重開後回到預設右下角（不再跳到左上角）。✔

### UI 與官網檢查
- 150% DPI、3840×2160 實際啟動 `dist\dl8.exe` 並以螢幕擷取（`tests\e2e.py`、`tests\screens.py`）檢查：主視窗各狀態、新增下載三分頁、選項六分頁與四語言、內容、刪除確認、右鍵選單、懸浮窗、系統匣選單、關於；Options 控制項灰方塊已修正（見 `docs\options.png`、`docs\options-integration.png`）。
- 官網以 `npm run build` 產出 `web/dist`，並以 headless Chrome 實際 render 1440px 寬度檢查版面、截圖與 DL6 梗區塊。

---

## 已知限制與未實測項目

- **Chrome 擴充功能未在真實 Chrome 中自動載入測試**：E2E 已驗證選項套用、登錄檔、原生訊息主機 manifest、擴充功能檔案寫出、`dl8-nmhost.exe` 的 framed JSON ping／add 協議與自動下載；但「在 Chrome 開啟開發者模式、手動載入未封裝項目、實際從 Chrome 按下載被攔截」屬 Chrome UI 操作，未列入自動化（擴充功能原始碼在 `chrome-extension/`，可手動載入驗證）。擴充功能沒有上架 Chrome Web Store。
- **氣球通知**：程式在完成時呼叫 `Shell_NotifyIconW(NIF_INFO)`（受選項控制），但 Windows 的通知可能被「專注輔助／勿擾」或系統設定抑制；E2E 未以影像驗證實際彈出。
- **從檔案總管拖放檔案**：主視窗與懸浮窗都註冊 `IDropTarget`（處理 `CF_HDROP`），並保留 `WM_DROPFILES` 作為 fallback；E2E 已用真實 Chrome 連結拖放驗證 OLE 路徑（s14），但未逐項自動化從檔案總管拖 `.torrent`／`.url`／`.txt` 實體檔案的滑鼠拖放。
- **檔案關聯套用／還原**：選項→整合的關聯清單、狀態查詢（本機 `.torrent` 目前預設為其他程式）與 `UserChoice` 雜湊演算法已以單元測試向量驗證；但為避免更動測試機既有關聯，E2E 沒有實際按下「套用關聯」寫入後再還原。
- **系統 Proxy／PAC**：不支援自動偵測，只支援手動 HTTP／SOCKS5 Proxy；Proxy 實際轉發未建立代理伺服器實測。
- **aria2 全域限速的突發性**：aria2 的全域速率限制以約 1 秒為單位補充額度，且在下載剛建立時可能先出現短暫 burst（實測 128 KB/s 限制下 2 MB 平均 82–108 KB/s、256 KB/s 單任務 7.5 s）；跨連線的總量仍受限制。長時間閒置後的第一個下載在部分環境（DNS 解析慢時）可能延遲數秒才開始接收資料。
- **BT 多檔任務的刪除**：勾選「同時刪除檔案」時會刪除任務根目錄（僅限位於下載資料夾內）與其 `.aria2`；未勾選則只移除紀錄。
- **重新下載**：會先刪除既有輸出檔與 `.aria2` 控制檔再重新加入；若檔案被其他程式鎖住，刪除失敗時 aria2 可能自動重新命名新檔。
- **工作列／系統匣**：E2E 以 `PostMessage(WM_APP_TRAY)` 模擬系統匣雙擊／右鍵；實際硬體滑鼠點擊系統匣圖示未自動化（系統匣圖示建立／更新由 `Shell_NotifyIconW` 傳回值與截圖確認）。
- **編輯→匯入 URL 清單文字檔**：使用系統 `IFileOpenDialog` 選檔（模態系統對話框），E2E 未自動點選該系統對話框；相同的清單解析改以命令列 `.txt` 參數與 Chrome 主機驗證。
- **RPC 埠固定 6800／自訂 aria2c 路徑**：選項可設定且驗證會重啟 aria2 套用參數與本地化錯誤（找不到 aria2c 時顯示錯誤對話框與紅點狀態列），但固定埠與自訂路徑僅以單元測試與啟動流程檢查，未逐項列入 E2E。
- **重新啟動 aria2 的 session 還原**：「aria2c 被外力殺掉後自動重啟一次並沿用 session」的程式路徑已實作（`Restarting`／`Relaunch`），未列入自動化 E2E。
- **官網**：daisyUI 官網的深色模式沿用 8-Zip 的 stock daisyUI dark theme 與相同切換邏輯；自動截圖以淺色模式為主，未逐一檢查深色模式每個區塊。
- **測試取捨**：E2E 的滑鼠操作假設測試桌面在前景（s14 會把 Chrome 測試視窗切到前景）；若執行期間有別的程式搶走焦點，可能造成偶發失敗。s14 僅在找不到 Chrome 時記為失敗，不支援其他瀏覽器自動化。
