//! Lightweight runtime localisation (繁體中文 / English / 简体中文 / 日本語).
//!
//! Keys are the Traditional Chinese source strings, so a missing translation falls back to
//! Traditional Chinese instead of showing an internal identifier. `t()` translates a plain
//! string, `tf()` translates a template containing `{}` placeholders and fills them in order.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    ZhTw = 0,
    En = 1,
    ZhCn = 2,
    Ja = 3,
}

pub const ALL_LANGS: [Lang; 4] = [Lang::ZhTw, Lang::En, Lang::ZhCn, Lang::Ja];

impl Lang {
    pub fn from_u8(v: u8) -> Lang {
        match v {
            1 => Lang::En,
            2 => Lang::ZhCn,
            3 => Lang::Ja,
            _ => Lang::ZhTw,
        }
    }

    pub fn index(self) -> u8 {
        self as u8
    }

    /// Language name shown in its own language.
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::ZhTw => "繁體中文",
            Lang::En => "English",
            Lang::ZhCn => "简体中文",
            Lang::Ja => "日本語",
        }
    }

    /// Best match for the Windows display language.
    pub fn system_default() -> Lang {
        let lang = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
        let primary = lang & 0x3FF;
        let sublang = (lang >> 10) & 0x3F;
        match primary {
            0x09 => Lang::En, // English
            0x11 => Lang::Ja, // Japanese
            0x04 => {
                if sublang == 2 || sublang == 4 {
                    Lang::ZhCn
                } else {
                    Lang::ZhTw
                }
            }
            _ => Lang::ZhTw,
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

/// Serialises the few tests that temporarily switch the global UI language.
#[cfg(test)]
pub(crate) static TEST_LANG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn set_lang(l: Lang) {
    CURRENT.store(l as u8, Ordering::Relaxed);
}

pub fn current_lang() -> Lang {
    Lang::from_u8(CURRENT.load(Ordering::Relaxed))
}

/// Translate `key` into the active language, falling back to the key itself.
pub fn t(key: &'static str) -> &'static str {
    let l = CURRENT.load(Ordering::Relaxed);
    if l == 0 {
        return key;
    }
    for (k, vals) in TABLE {
        if *k == key {
            let s = vals[(l - 1) as usize];
            if !s.is_empty() {
                return s;
            }
            break;
        }
    }
    key
}

/// Translate a `{}` template and substitute the arguments in order.
pub fn tf(key: &'static str, args: &[&str]) -> String {
    let mut out = String::new();
    let mut it = args.iter();
    let mut rest = t(key);
    while let Some(pos) = rest.find("{}") {
        out.push_str(&rest[..pos]);
        if let Some(a) = it.next() {
            out.push_str(a);
        }
        rest = &rest[pos + 2..];
    }
    out.push_str(rest);
    out
}

/// (Traditional Chinese key, [English, 简体中文, 日本語])
static TABLE: &[(&str, [&str; 3])] = &[
    ("不限", ["Unlimited", "不限", "無制限"]),
    ("未知", ["Unknown", "未知", "不明"]),
    ("未知檔案", ["Unknown file", "未知文件", "不明なファイル"]),
    ("Magnet 中繼資料", ["Magnet metadata", "Magnet 元数据", "Magnet メタデータ"]),
    ("錯誤碼 {}", ["Error code {}", "错误代码 {}", "エラーコード {}"]),
    ("錯誤碼 {}：{}", ["Error code {}: {}", "错误代码 {}：{}", "エラーコード {}：{}"]),
    ("下載中", ["Downloading", "下载中", "ダウンロード中"]),
    ("等待中", ["Queued", "等待中", "待機中"]),
    ("已暫停", ["Paused", "已暂停", "一時停止"]),
    ("錯誤", ["Error", "错误", "エラー"]),
    ("已完成", ["Completed", "已完成", "完了"]),
    ("已移除", ["Removed", "已移除", "削除済み"]),
    ("影片", ["Video", "视频", "動画"]),
    ("音樂", ["Music", "音乐", "音楽"]),
    ("圖片", ["Image", "图片", "画像"]),
    ("文件", ["Documents", "文档", "文書"]),
    ("壓縮檔", ["Archives", "压缩包", "圧縮ファイル"]),
    ("軟體", ["Software", "软件", "ソフトウェア"]),
    ("其他", ["Other", "其他", "その他"]),
    ("Metalink 檔案", ["Metalink file", "Metalink 文件", "Metalink ファイル"]),
    ("Torrent 檔案", ["Torrent file", "Torrent 文件", "Torrent ファイル"]),
    ("aria2 日誌", ["aria2 log", "aria2 日志", "aria2 ログ"]),
    ("{} 已完成下載。", ["{} has finished downloading.", "{} 已完成下载。", "{} のダウンロードが完了しました。"]),
    ("下載完成", ["Download complete", "下载完成", "ダウンロード完了"]),
    ("下載完成：{}", ["Download complete: {}", "下载完成：{}", "ダウンロード完了：{}"]),
    ("全部暫停", ["Pause All", "全部暂停", "すべて一時停止"]),
    ("全部開始", ["Start All", "全部开始", "すべて開始"]),
    ("剪貼簿中沒有網址。", ["There is no URL on the clipboard.", "剪贴板中没有网址。", "クリップボードに URL がありません。"]),
    ("匯入 URL 清單文字檔", ["Import URL list text file", "导入 URL 列表文本文件", "URL リストのテキスト ファイルをインポート"]),
    ("已套用「{}」的下載選項。", ["Applied download options for \"{}\".", "已应用「{}」的下载选项。", "「{}」のダウンロード オプションを適用しました。"]),
    ("已將全域速度限制設為 {}", ["Global speed limit set to {}", "已将全局速度限制设为 {}", "全体速度制限を {} に設定しました"]),
    ("已暫停 {} 個任務。", ["Paused {} task(s).", "已暂停 {} 个任务。", "{} 件のタスクを一時停止しました。"]),
    ("已暫停全部下載（{} 個任務）。", ["Paused all downloads ({} task(s)).", "已暂停全部下载（{} 个任务）。", "すべてのダウンロードを一時停止しました（{} 件）。"]),
    ("已繼續 {} 個下載、重試 {} 個任務。", ["Resumed {} download(s) and retried {} task(s).", "已继续 {} 个下载、重试 {} 个任务。", "{} 件のダウンロードを再開し、{} 件のタスクを再試行しました。"]),
    ("已繼續 {} 個下載。", ["Resumed {} download(s).", "已继续 {} 个下载。", "{} 件のダウンロードを再開しました。"]),
    ("已複製 {} 個網址。", ["Copied {} URL(s).", "已复制 {} 个网址。", "{} 件の URL をコピーしました。"]),
    ("已重新開始下載 {} 個任務。", ["Restarted {} task(s).", "已重新开始下载 {} 个任务。", "{} 件のタスクを再ダウンロードしました。"]),
    ("已開始全部下載（{} 個暫停的任務）。", ["Started all downloads ({} paused task(s)).", "已开始全部下载（{} 个暂停的任务）。", "すべてのダウンロードを開始しました（一時停止 {} 件）。"]),
    ("從剪貼簿新增下載", ["Added download from clipboard", "从剪贴板新增下载", "クリップボードからダウンロードを追加しました"]),
    ("找不到檔案：{}", ["File not found: {}", "找不到文件：{}", "ファイルが見つかりません：{}"]),
    ("找不到資料夾或檔案：{}", ["Folder or file not found: {}", "找不到文件夹或文件：{}", "フォルダーまたはファイルが見つかりません：{}"]),
    ("文字檔 (*.txt)", ["Text files (*.txt)", "文本文件 (*.txt)", "テキスト ファイル (*.txt)"]),
    ("新增下載…", ["Add Download…", "新增下载…", "ダウンロードの追加…"]),
    ("正在新增 {} 個下載…", ["Adding {} download(s)…", "正在新增 {} 个下载…", "{} 件のダウンロードを追加しています…"]),
    ("正在重試 {} 個任務。", ["Retrying {} task(s).", "正在重试 {} 个任务。", "{} 件のタスクを再試行しています。"]),
    ("無法與 aria2 背景工作執行緒通訊。", ["Cannot communicate with the aria2 background worker.", "无法与 aria2 后台工作线程通信。", "aria2 バックグラウンド ワーカーと通信できません。"]),
    ("無法讀取檔案：{}", ["Cannot read file: {}", "无法读取文件：{}", "ファイルを読み込めません：{}"]),
    ("無法重新加入 aria2：缺少 .torrent／.metalink 資料。", ["Cannot re-add to aria2: missing .torrent/.metalink data.", "无法重新加入 aria2：缺少 .torrent／.metalink 数据。", "aria2 に再追加できません：.torrent／.metalink データがありません。"]),
    ("目前沒有 aria2 日誌。", ["There is no aria2 log yet.", "目前没有 aria2 日志。", "aria2 ログはまだありません。"]),
    ("結束", ["Exit", "退出", "終了"]),
    ("自訂…", ["Custom…", "自定义…", "カスタム…"]),
    ("速度限制", ["Speed Limit", "速度限制", "速度制限"]),
    ("顯示主視窗", ["Show Main Window", "显示主窗口", "メイン ウィンドウを表示"]),
    ("DL8 — 總速度 {}，下載中 {}，已完成 {}", ["DL8 — Total {} · Downloading {} · Completed {}", "DL8 — 总速度 {}，下载中 {}，已完成 {}", "DL8 — 合計速度 {}、ダウンロード中 {}、完了 {}"]),
    ("aria2 已連線", ["aria2 connected", "aria2 已连接", "aria2 接続済み"]),
    ("aria2 未連線", ["aria2 not connected", "aria2 未连接", "aria2 未接続"]),
    ("下載(&D)", ["&Download", "下载(&D)", "ダウンロード(&D)"]),
    ("下載中 {}", ["Downloading {}", "下载中 {}", "ダウンロード中 {}"]),
    ("仍有 {} 個未完成的下載，確定要結束 DL8 嗎？\n未完成的下載會保留，下次開啟時可繼續。", ["There are still {} unfinished download(s). Exit DL8 anyway?\nUnfinished downloads are kept and can be resumed next time.", "仍有 {} 个未完成的下载，确定要退出 DL8 吗？\n未完成的下载会保留，下次打开时可继续。", "未完了のダウンロードが {} 件あります。DL8 を終了しますか？\n未完了のダウンロードは保存され、次回起動時に再開できます。"]),
    ("內容", ["Properties", "属性", "プロパティ"]),
    ("全選\tCtrl+A", ["Select All\tCtrl+A", "全选\tCtrl+A", "すべて選択\tCtrl+A"]),
    ("分類樹", ["Category Tree", "分类树", "カテゴリ ツリー"]),
    ("刪除…\tDel", ["Delete…\tDel", "删除…\tDel", "削除…\tDel"]),
    ("匯入 URL 清單文字檔…", ["Import URL List File…", "导入 URL 列表文本文件…", "URL リスト ファイルをインポート…"]),
    ("就緒", ["Ready", "就绪", "準備完了"]),
    ("工具(&T)", ["&Tools", "工具(&T)", "ツール(&T)"]),
    ("已完成 {}", ["Completed {}", "已完成 {}", "完了 {}"]),
    ("已新增下載：{}", ["Added download: {}", "已新增下载：{}", "ダウンロードを追加しました：{}"]),
    ("已最小化到系統匣", ["Minimized to the system tray", "已最小化到系统托盘", "システム トレイに最小化しました"]),
    ("已連線至 aria2", ["Connected to aria2", "已连接到 aria2", "aria2 に接続しました"]),
    ("從剪貼簿新增\tCtrl+V", ["Add from Clipboard\tCtrl+V", "从剪贴板新增\tCtrl+V", "クリップボードから追加\tCtrl+V"]),
    ("從清單移除", ["Remove from List", "从列表移除", "リストから削除"]),
    ("懸浮窗", ["Floating Window", "悬浮窗", "フローティング ウィンドウ"]),
    ("新增下載…\tCtrl+N", ["Add Download…\tCtrl+N", "新增下载…\tCtrl+N", "ダウンロードの追加…\tCtrl+N"]),
    ("暫停", ["Pause", "暂停", "一時停止"]),
    ("檔案(&F)", ["&File", "文件(&F)", "ファイル(&F)"]),
    ("檢視(&V)", ["&View", "查看(&V)", "表示(&V)"]),
    ("無法新增下載「{}」：{}", ["Cannot add download \"{}\": {}", "无法新增下载「{}」：{}", "ダウンロード「{}」を追加できません：{}"]),
    ("無法新增下載：{}", ["Cannot add download: {}", "无法新增下载：{}", "ダウンロードを追加できません：{}"]),
    ("無法重新加入下載：{}", ["Cannot re-add download: {}", "无法重新加入下载：{}", "ダウンロードを再追加できません：{}"]),
    ("系統匣圖示", ["Tray Icon", "系统托盘图标", "トレイ アイコン"]),
    ("結束(&X)", ["E&xit", "退出(&X)", "終了(&X)"]),
    ("編輯(&E)", ["&Edit", "编辑(&E)", "編集(&E)"]),
    ("總速度 {}", ["Total speed {}", "总速度 {}", "合計速度 {}"]),
    ("複製網址\tCtrl+C", ["Copy URL\tCtrl+C", "复制网址\tCtrl+C", "URL をコピー\tCtrl+C"]),
    ("詳細資訊面板", ["Details Panel", "详细信息面板", "詳細情報パネル"]),
    ("說明(&H)", ["&Help", "帮助(&H)", "ヘルプ(&H)"]),
    ("貼上並新增", ["Paste and Add", "粘贴并新增", "貼り付けて追加"]),
    ("選項…", ["Options…", "选项…", "オプション…"]),
    ("重新下載", ["Redownload", "重新下载", "再ダウンロード"]),
    ("重新整理\tF5", ["Refresh\tF5", "刷新\tF5", "最新の情報に更新\tF5"]),
    ("開啟檔案", ["Open File", "打开文件", "ファイルを開く"]),
    ("開啟資料夾", ["Open Folder", "打开文件夹", "フォルダーを開く"]),
    ("開始／繼續", ["Start / Resume", "开始／继续", "開始／再開"]),
    ("關於 DL8(&A)", ["&About DL8", "关于 DL8(&A)", "DL8 について(&A)"]),
    ("限速：{}", ["Limit: {}", "限速：{}", "制限：{}"]),
    ("找不到資源（HTTP 404 或檔案不存在）", ["Resource not found (HTTP 404 or missing file)", "找不到资源（HTTP 404 或文件不存在）", "リソースが見つかりません（HTTP 404 またはファイルが存在しない）"]),
    ("DL8 是使用 Rust 與原生 Win32 GUI 撰寫的 Windows 下載管理員：左側分類樹、右側下載清單、工具列、詳細資訊面板與懸浮窗。下載引擎採用 aria2（JSON-RPC），支援 HTTP／HTTPS／FTP、magnet 與 torrent。", ["DL8 is a Windows download manager written in Rust with a native Win32 GUI: category tree on the left, download list on the right, toolbar, details panel and floating window. Downloads are handled by aria2 (JSON-RPC) and support HTTP/HTTPS/FTP, magnet and torrent.", "DL8 是使用 Rust 与原生 Win32 GUI 编写的 Windows 下载管理器：左侧分类树、右侧下载列表、工具栏、详细信息面板与悬浮窗。下载引擎采用 aria2（JSON-RPC），支持 HTTP／HTTPS／FTP、magnet 与 torrent。", "DL8 は Rust とネイティブ Win32 GUI で作成された Windows 用ダウンロード マネージャーです。左にカテゴリ ツリー、右にダウンロード一覧、ツール バー、詳細情報パネル、フローティング ウィンドウを備えています。ダウンロード エンジンには aria2（JSON-RPC）を使用し、HTTP／HTTPS／FTP、magnet、torrent に対応します。"]),
    ("專案：https://github.com/abbychau/DL8", ["Project: https://github.com/abbychau/DL8", "项目：https://github.com/abbychau/DL8", "プロジェクト：https://github.com/abbychau/DL8"]),
    ("網站：https://abbychau.github.io/DL8/", ["Website: https://abbychau.github.io/DL8/", "网站：https://abbychau.github.io/DL8/", "サイト：https://abbychau.github.io/DL8/"]),
    ("GID", ["GID", "GID", "GID"]),
    ("HTTP 使用者", ["HTTP user", "HTTP 用户名", "HTTP ユーザー"]),
    ("KB/s（0 = 不限）", ["KB/s (0 = unlimited)", "KB/s（0 = 不限）", "KB/s（0 = 無制限）"]),
    ("URL 為空時無法確定；驗證失敗會顯示訊息。", ["OK is disabled while no URL is entered; validation errors are shown in a message.", "URL 为空时无法确定；验证失败会显示消息。", "URL が空のときは［OK］を押せません。入力エラーはメッセージで表示されます。"]),
    ("aria2 版本：{}", ["aria2 version: {}", "aria2 版本：{}", "aria2 バージョン：{}"]),
    ("magnet 與 .torrent 會先取得中繼資料再開始下載；分類選擇「自動」時會依副檔名自動判斷。", ["magnet and .torrent sources fetch metadata first before downloading; with category \"Auto\" the type is chosen from the file extension.", "magnet 与 .torrent 会先获取元数据再开始下载；分类选择「自动」时会按扩展名自动判断。", "magnet と .torrent は先にメタデータを取得してからダウンロードを開始します。カテゴリが「自動」の場合は拡張子から自動判定します。"]),
    ("下載選項（以 aria2.changeOption 即時套用）", ["Download options (applied live via aria2.changeOption)", "下载选项（以 aria2.changeOption 即时应用）", "ダウンロード オプション（aria2.changeOption で即時適用）"]),
    ("任務資訊", ["Task information", "任务信息", "タスク情報"]),
    ("例如 512 = 512 KB/s", ["e.g. 512 = 512 KB/s", "例如 512 = 512 KB/s", "例：512 = 512 KB/s"]),
    ("修改後按「確定」立即套用；已完成或已移除的任務無法修改。", ["Changes are applied when you press OK; completed or removed tasks cannot be modified.", "修改后按「确定」立即应用；已完成或已移除的任务无法修改。", "変更は［OK］で即時適用されます。完了済みまたは削除済みのタスクは変更できません。"]),
    ("儲存資料夾", ["Save folder", "保存文件夹", "保存先フォルダー"]),
    ("儲存路徑", ["Save path", "保存路径", "保存先パス"]),
    ("全域下載速度限制（KB/s，0 = 不限）：", ["Global download speed limit (KB/s, 0 = unlimited):", "全局下载速度限制（KB/s，0 = 不限）：", "全体のダウンロード速度制限（KB/s、0 = 無制限）："]),
    ("分割數", ["Split", "分段数", "分割数"]),
    ("分片數", ["Pieces", "分片数", "ピース数"]),
    ("分類", ["Category", "分类", "カテゴリ"]),
    ("刪除", ["Delete", "删除", "削除"]),
    ("十六進位字串：SHA-256 64 碼、SHA-1 40 碼、MD5 32 碼（選填）", ["Hexadecimal string: 64 chars for SHA-256, 40 for SHA-1, 32 for MD5 (optional)", "十六进制字符串：SHA-256 64 位、SHA-1 40 位、MD5 32 位（选填）", "16 進数の文字列：SHA-256 は 64 桁、SHA-1 は 40 桁、MD5 は 32 桁（任意）"]),
    ("取消", ["Cancel", "取消", "キャンセル"]),
    ("另存檔名（選填）", ["Save as (optional)", "另存文件名（选填）", "別名で保存（任意）"]),
    ("同時刪除已下載／未完成的檔案與 .aria2 控制檔", ["Also delete downloaded/partial files and .aria2 control files", "同时删除已下载／未完成的文件与 .aria2 控制文件", "ダウンロード済み／未完了のファイルと .aria2 制御ファイルも削除する"]),
    ("基本", ["Basic", "基本", "基本"]),
    ("大小", ["Size", "大小", "サイズ"]),
    ("完成時間", ["Completed at", "完成时间", "完了日時"]),
    ("密碼", ["Password", "密码", "パスワード"]),
    ("專案說明", ["About this project", "项目说明", "プロジェクトについて"]),
    ("已完成的任務無法修改下載選項。", ["Download options of completed tasks cannot be modified.", "已完成的任务无法修改下载选项。", "完了したタスクのダウンロード オプションは変更できません。"]),
    ("平均速度", ["Average speed", "平均速度", "平均速度"]),
    ("建立時間", ["Added at", "建立时间", "追加日時"]),
    ("建置時間：{}", ["Build time: {}", "构建时间：{}", "ビルド日時：{}"]),
    ("從剪貼簿貼上", ["Paste from Clipboard", "从剪贴板粘贴", "クリップボードから貼り付け"]),
    ("授權：MIT License　｜　下載引擎：aria2 1.37.0（GPLv2+，https://aria2.github.io/）", ["License: MIT License ｜ Download engine: aria2 1.37.0 (GPLv2+, https://aria2.github.io/)", "许可：MIT License　｜　下载引擎：aria2 1.37.0（GPLv2+，https://aria2.github.io/）", "ライセンス：MIT License　｜　ダウンロード エンジン：aria2 1.37.0（GPLv2+、https://aria2.github.io/）"]),
    ("新增下載", ["Add Download", "新增下载", "ダウンロードの追加"]),
    ("未知（aria2 未連線）", ["Unknown (aria2 not connected)", "未知（aria2 未连接）", "不明（aria2 未接続）"]),
    ("校驗", ["Checksum", "校验", "チェックサム"]),
    ("校驗值", ["Checksum value", "校验值", "チェックサム値"]),
    ("檔名", ["File name", "文件名", "ファイル名"]),
    ("檔名含有無效字元。", ["The file name contains invalid characters.", "文件名含有无效字符。", "ファイル名に使用できない文字が含まれています。"]),
    ("每伺服器連線數", ["Connections per server", "每服务器连接数", "サーバーごとの接続数"]),
    ("清除", ["Clear", "清除", "クリア"]),
    ("瀏覽…", ["Browse…", "浏览…", "参照…"]),
    ("無", ["None", "无", "なし"]),
    ("版本 {}", ["Version {}", "版本 {}", "バージョン {}"]),
    ("狀態", ["Status", "状态", "状態"]),
    ("確定", ["OK", "确定", "OK"]),
    ("確定要刪除選取的 {} 個任務嗎？", ["Delete the {} selected task(s)?", "确定要删除选中的 {} 个任务吗？", "選択した {} 件のタスクを削除しますか？"]),
    ("網址", ["URL", "网址", "URL"]),
    ("網址（一行一個；支援 http://、https://、ftp://、magnet:? 或本機 .torrent／.metalink 路徑）", ["URLs (one per line; http://, https://, ftp://, magnet:? or local .torrent/.metalink paths)", "网址（一行一个；支持 http://、https://、ftp://、magnet:? 或本地 .torrent／.metalink 路径）", "URL（1 行に 1 つ。http://、https://、ftp://、magnet:?、またはローカルの .torrent／.metalink パスに対応）"]),
    ("自動", ["Auto", "自动", "自動"]),
    ("自訂速度限制", ["Custom Speed Limit", "自定义速度限制", "カスタム速度制限"]),
    ("請選擇儲存資料夾。", ["Please choose a save folder.", "请选择保存文件夹。", "保存先フォルダーを選択してください。"]),
    ("速度", ["Speed", "速度", "速度"]),
    ("連線數", ["Connections", "连接数", "接続数"]),
    ("進度", ["Progress", "进度", "進捗"]),
    ("進階", ["Advanced", "高级", "詳細設定"]),
    ("進階選項為選填；留空時使用 aria2 預設值。", ["Advanced fields are optional; empty values use aria2 defaults.", "高级选项为选填；留空时使用 aria2 默认值。", "詳細設定は任意です。空欄の場合は aria2 の既定値が使われます。"]),
    ("選擇儲存資料夾", ["Choose Save Folder", "选择保存文件夹", "保存先フォルダーの選択"]),
    ("錯誤訊息", ["Error message", "错误信息", "エラー メッセージ"]),
    ("鏡像", ["Mirrors", "镜像", "ミラー"]),
    ("鏡像會與主網址一起交給 aria2 作為備用來源；僅套用於 http／https／ftp 網址。", ["Mirrors are passed to aria2 together with the main URL as fallback sources; applies to http/https/ftp URLs only.", "镜像会与主网址一起交给 aria2 作为备用来源；仅应用于 http／https／ftp 网址。", "ミラーは予備ソースとしてメイン URL と一緒に aria2 に渡されます。http／https／ftp の URL にのみ適用されます。"]),
    ("鏡像網址無效：{}", ["Invalid mirror URL: {}", "镜像网址无效：{}", "ミラー URL が無効です：{}"]),
    ("鏡像網址（一行一個，選填）", ["Mirror URLs (one per line, optional)", "镜像网址（一行一个，选填）", "ミラー URL（1 行に 1 つ、任意）"]),
    ("開啟日誌資料夾", ["Open Log Folder", "打开日志文件夹", "ログ フォルダーを開く"]),
    ("開始下載", ["Start download", "开始下载", "ダウンロードを開始"]),
    ("關於 DL8", ["About DL8", "关于 DL8", "DL8 について"]),
    ("關閉", ["Close", "关闭", "閉じる"]),
    ("類型", ["Type", "类型", "種類"]),
    ("（1–16）", ["(1–16)", "（1–16）", "（1–16）"]),
    ("0 = 自動選擇可用埠；固定通常為 6800", ["0 = pick a free port automatically; fixed is usually 6800", "0 = 自动选择可用端口；固定通常为 6800", "0 = 空いているポートを自動選択、固定の場合は通常 6800"]),
    ("BT 最大 peers", ["BT max peers", "BT 最大 peers", "BT 最大ピア数"]),
    ("BT 監聽埠", ["BT listen port", "BT 监听端口", "BT 待ち受けポート"]),
    ("BT 監聽埠必須是 0（自動）或 1024–65535。", ["The BT listen port must be 0 (automatic) or 1024–65535.", "BT 监听端口必须是 0（自动）或 1024–65535。", "BT 待ち受けポートは 0（自動）または 1024–65535 にしてください。"]),
    ("BitTorrent", ["BitTorrent", "BitTorrent", "BitTorrent"]),
    ("MB（1–16）", ["MB (1–16)", "MB（1–16）", "MB（1–16）"]),
    ("Proxy", ["Proxy", "Proxy", "プロキシ"]),
    ("Proxy 埠", ["Proxy port", "代理端口", "プロキシ ポート"]),
    ("Proxy 套用於所有 HTTP／HTTPS／FTP 下載（aria2 的 --all-proxy）。不支援 PAC 或系統 Proxy 自動偵測。", ["The proxy is used for all HTTP/HTTPS/FTP downloads (aria2 --all-proxy). PAC or automatic system proxy detection is not supported.", "代理应用于所有 HTTP／HTTPS／FTP 下载（aria2 的 --all-proxy）。不支持 PAC 或系统代理自动检测。", "プロキシはすべての HTTP／HTTPS／FTP ダウンロードに適用されます（aria2 の --all-proxy）。PAC やシステム プロキシの自動検出には対応していません。"]),
    ("RPC 埠", ["RPC port", "RPC 端口", "RPC ポート"]),
    ("RPC 埠必須是 0（自動）或 1024–65535。", ["The RPC port must be 0 (automatic) or 1024–65535.", "RPC 端口必须是 0（自动）或 1024–65535。", "RPC ポートは 0（自動）または 1024–65535 にしてください。"]),
    ("aria2", ["aria2", "aria2", "aria2"]),
    ("aria2 版本與狀態：", ["aria2 version and status:", "aria2 版本与状态：", "aria2 のバージョンと状態："]),
    ("aria2 狀態", ["aria2 status", "aria2 状态", "aria2 の状態"]),
    ("aria2c 路徑", ["aria2c path", "aria2c 路径", "aria2c のパス"]),
    ("session 保存與還原（重新開啟後接續未完成的下載）", ["Save and restore session (resume unfinished downloads after restart)", "session 保存与还原（重新打开后继续未完成的下载）", "セッションの保存と復元（再起動後に未完了のダウンロードを再開）"]),
    ("{}（已連線）", ["{} (connected)", "{}（已连接）", "{}（接続済み）"]),
    ("一般", ["General", "常规", "一般"]),
    ("下載", ["Download", "下载", "ダウンロード"]),
    ("不使用", ["None", "不使用", "使用しない"]),
    ("主機", ["Host", "主机", "ホスト"]),
    ("介面", ["Interface", "界面", "インターフェイス"]),
    ("介面選項在按「套用」或「確定」後立即生效。", ["Interface options take effect immediately after Apply or OK.", "界面选项在按「应用」或「确定」后立即生效。", "インターフェイスのオプションは［適用］または［OK］ですぐに反映されます。"]),
    ("例如 --all-proxy=http://127.0.0.1:8080 --user-agent=MyUA（留空 = 無）", ["e.g. --all-proxy=http://127.0.0.1:8080 --user-agent=MyUA (empty = none)", "例如 --all-proxy=http://127.0.0.1:8080 --user-agent=MyUA（留空 = 无）", "例：--all-proxy=http://127.0.0.1:8080 --user-agent=MyUA（空欄 = なし）"]),
    ("做種時間", ["Seed time", "做种时间", "シード時間"]),
    ("做種比例", ["Seed ratio", "做种比例", "シード比率"]),
    ("做種比例必須是 0 到 100 之間的數字。", ["Seed ratio must be a number between 0 and 100.", "做种比例必须是 0 到 100 之间的数字。", "シード比率は 0 から 100 の数値にしてください。"]),
    ("全域最大下載速度", ["Global max download speed", "全局最大下载速度", "全体の最大ダウンロード速度"]),
    ("分鐘（0 = 不限）", ["minutes (0 = unlimited)", "分钟（0 = 不限）", "分（0 = 無制限）"]),
    ("剪貼簿", ["Clipboard", "剪贴板", "クリップボード"]),
    ("勾選要由 DL8 開啟的類型，再按「套用關聯」。取消勾選並套用會還原先前的登錄值；絕不更動其他程式的設定。", ["Check the types to open with DL8, then click Apply associations. Unchecking and applying restores the previous registry values; other programs' settings are never touched.", "勾选要由 DL8 打开的类型，再按「应用关联」。取消勾选并应用会还原之前的注册表值；绝不动其他程序的设置。", "DL8 で開く種類にチェックを入れ、［関連付けを適用］を押します。チェックを外して適用すると以前のレジストリ値に戻ります。他のプログラムの設定は変更しません。"]),
    ("只有從系統匣圖示選單按「結束」（或檔案 → 結束）才會真正關閉程式與 aria2c.exe。", ["The program and aria2c.exe only really exit when you choose Exit from the tray icon menu (or File → Exit).", "只有从系统托盘图标菜单按「退出」（或文件 → 退出）才会真正关闭程序与 aria2c.exe。", "トレイ アイコンのメニューで［終了］を選んだとき（またはファイル → 終了）にのみ、プログラムと aria2c.exe が完全に終了します。"]),
    ("同時下載數", ["Concurrent downloads", "同时下载数", "同時ダウンロード数"]),
    ("啟動與完成", ["Startup and completion", "启动与完成", "起動と完了"]),
    ("啟用 DHT", ["Enable DHT", "启用 DHT", "DHT を有効にする"]),
    ("啟用 LPD", ["Enable LPD", "启用 LPD", "LPD を有効にする"]),
    ("啟用 PEX（Peer Exchange）", ["Enable PEX (Peer Exchange)", "启用 PEX（Peer Exchange）", "PEX（Peer Exchange）を有効にする"]),
    ("埠", ["Port", "端口", "ポート"]),
    ("執行檔 (*.exe)", ["Executable (*.exe)", "可执行文件 (*.exe)", "実行ファイル (*.exe)"]),
    ("套用", ["Apply", "应用", "適用"]),
    ("套用關聯", ["Apply associations", "应用关联", "関連付けを適用"]),
    ("完成後做種（BT）", ["Seed after completion (BT)", "完成后做种（BT）", "完了後にシードする（BT）"]),
    ("完成後開啟目的地資料夾", ["Open destination folder when done", "完成后打开目标文件夹", "完了後に保存先フォルダーを開く"]),
    ("完成時顯示通知", ["Show notification when done", "完成时显示通知", "完了時に通知を表示"]),
    ("已套用 {} 個類型：現在由 DL8 開啟。", ["Applied {} type(s): now opened with DL8.", "已应用 {} 个类型：现在由 DL8 打开。", "{} 件の種類に適用しました：DL8 で開くようになりました。"]),
    ("已套用：{} 個由 DL8 開啟。\n{} 個類型仍由其他程式開啟，請到 Windows「預設應用程式」設定中選擇 DL8。", ["Applied: {} opened with DL8.\n{} type(s) are still opened by another program; choose DL8 in Windows Default apps.", "已应用：{} 个由 DL8 打开。\n{} 个类型仍由其他程序打开，请到 Windows「默认应用」设置中选择 DL8。", "適用しました：{} 件は DL8 で開きます。\n{} 件は他のプログラムで開かれたままです。Windows の「既定のアプリ」で DL8 を選択してください。"]),
    ("已移除 DL8 的關聯登錄。", ["Removed DL8's association entries.", "已移除 DL8 的关联注册。", "DL8 の関連付け登録を削除しました。"]),
    ("已連線", ["Connected", "已连接", "接続済み"]),
    ("帳號", ["User name", "账号", "ユーザー名"]),
    ("懸浮窗可拖放連結與 .torrent 檔案，單擊或雙擊可叫出主視窗。", ["Drop links or .torrent files onto the floating window; click or double-click it to bring up the main window.", "悬浮窗可拖放链接与 .torrent 文件，单击或双击可叫出主窗口。", "フローティング ウィンドウにはリンクや .torrent ファイルをドロップできます。クリックまたはダブルクリックでメイン ウィンドウを表示します。"]),
    ("懸浮窗置頂", ["Floating window always on top", "悬浮窗置顶", "フローティング ウィンドウを最前面に固定"]),
    ("懸浮窗與系統匣", ["Floating window and tray", "悬浮窗与系统托盘", "フローティング ウィンドウとトレイ"]),
    ("手動", ["Manual", "手动", "手動"]),
    ("找不到指定的 aria2c.exe：{}", ["The specified aria2c.exe was not found: {}", "找不到指定的 aria2c.exe：{}", "指定された aria2c.exe が見つかりません：{}"]),
    ("找到 aria2c.exe：{}", ["Found aria2c.exe: {}", "找到 aria2c.exe：{}", "aria2c.exe が見つかりました：{}"]),
    ("找到 aria2c.exe：{}（版本 {}）", ["Found aria2c.exe: {} (version {})", "找到 aria2c.exe：{}（版本 {}）", "aria2c.exe が見つかりました：{}（バージョン {}）"]),
    ("新增時顯示確認對話框", ["Show confirmation dialog when adding", "新增时显示确认对话框", "追加時に確認ダイアログを表示"]),
    ("最小分割大小", ["Min split size", "最小分段大小", "最小分割サイズ"]),
    ("最小化到系統匣", ["Minimize to the system tray", "最小化到系统托盘", "システム トレイに最小化"]),
    ("有待完成任務時關閉前確認", ["Confirm before closing while tasks are unfinished", "有待完成任务时关闭前确认", "未完了のタスクがあるときは終了前に確認"]),
    ("未連線", ["Not connected", "未连接", "未接続"]),
    ("未連線：{}", ["Not connected: {}", "未连接：{}", "未接続：{}"]),
    ("檔案", ["File", "文件", "ファイル"]),
    ("檔案配置", ["File allocation", "文件分配", "ファイル割り当て"]),
    ("檔案關聯", ["File associations", "文件关联", "ファイルの関連付け"]),
    ("每伺服器最大連線", ["Max connections per server", "每服务器最大连接", "サーバーごとの最大接続数"]),
    ("無（none）", ["None (none)", "无（none）", "なし（none）"]),
    ("留空 = 優先使用 dl8.exe 同資料夾的 aria2c.exe，其次為 PATH 與自訂路徑。", ["Empty = prefer aria2c.exe next to dl8.exe, then PATH and the custom path.", "留空 = 优先使用 dl8.exe 同文件夹的 aria2c.exe，其次为 PATH 与自定义路径。", "空欄 = dl8.exe と同じフォルダーの aria2c.exe を優先し、次に PATH とカスタム パスを使用。"]),
    ("監視剪貼簿", ["Monitor clipboard", "监视剪贴板", "クリップボードを監視"]),
    ("確定要重設所有設定嗎？\n所有選項（含語言、下載資料夾與速度限制）都會恢復預設值，此動作無法復原。", ["Reset all settings?\nEvery option (including language, download folder and speed limit) returns to its default; this cannot be undone.", "确定要重置所有设置吗？\n所有选项（含语言、下载文件夹与速度限制）都会恢复默认值，此操作无法撤销。", "すべての設定をリセットしますか？\n言語、保存先フォルダー、速度制限を含むすべてのオプションが既定値に戻ります。この操作は元に戻せません。"]),
    ("秒（1–600）", ["seconds (1–600)", "秒（1–600）", "秒（1–600）"]),
    ("系統匣", ["System tray", "系统托盘", "システム トレイ"]),
    ("續傳（接續未完成的下載）", ["Resume (continue unfinished downloads)", "续传（接续未完成的下载）", "レジューム（未完了のダウンロードを継続）"]),
    ("自動重試次數", ["Automatic retries", "自动重试次数", "自動再試行回数"]),
    ("複製連結後直接開始下載（不顯示新增下載對話框）", ["Start downloading immediately after copying a link (do not show the Add Download dialog)", "复制链接后直接开始下载（不显示新增下载对话框）", "リンクをコピーしたらすぐにダウンロードを開始（ダウンロードの追加ダイアログを表示しない）"]),
    ("視窗與清單", ["Window and list", "窗口与列表", "ウィンドウと一覧"]),
    ("記住視窗與欄位", ["Remember window and columns", "记住窗口与列", "ウィンドウと列を記憶する"]),
    ("語言", ["Language", "语言", "言語"]),
    ("請輸入 Proxy 主機位址。", ["Please enter the proxy host.", "请输入 Proxy 主机地址。", "プロキシのホストを入力してください。"]),
    ("請輸入有效的 Proxy 埠（1–65535）。", ["Please enter a valid proxy port (1–65535).", "请输入有效的 Proxy 端口（1–65535）。", "有効なプロキシ ポート（1–65535）を入力してください。"]),
    ("請選擇預設下載資料夾。", ["Please choose the default download folder.", "请选择默认下载文件夹。", "既定のダウンロード フォルダーを選択してください。"]),
    ("連線", ["Connection", "连接", "接続"]),
    ("連線與 BT", ["Connection && BT", "连接与 BT", "接続と BT"]),
    ("下載狀態", ["Download Status", "下载状态", "ダウンロード状態"]),
    ("檔案分類", ["File Categories", "文件分类", "ファイル分類"]),
    ("逾時", ["Timeout", "超时", "タイムアウト"]),
    ("選擇 aria2c.exe", ["Select aria2c.exe", "选择 aria2c.exe", "aria2c.exe の選択"]),
    ("選擇介面顯示語言；按「套用」或「確定」後立即生效。", ["Choose the interface language; it takes effect after Apply or OK.", "选择界面显示语言；按「应用」或「确定」后立即生效。", "表示言語を選択します。［適用］または［OK］で反映されます。"]),
    ("選擇預設下載資料夾", ["Choose Default Download Folder", "选择默认下载文件夹", "既定のダウンロード フォルダーの選択"]),
    ("選項", ["Options", "选项", "オプション"]),
    ("重新檢查", ["Check again", "重新检查", "再確認"]),
    ("重設所有設定", ["Reset all settings", "重置所有设置", "すべての設定をリセット"]),
    ("重設欄寬", ["Reset column widths", "重置列宽", "列幅をリセット"]),
    ("重試與逾時", ["Retries and timeout", "重试与超时", "再試行とタイムアウト"]),
    ("開啟監視剪貼簿後，複製 http、https、ftp 或 magnet 連結會自動新增下載；未勾選直接開始時會先開啟「新增下載」對話框。", ["With clipboard monitoring on, copying an http, https, ftp or magnet link adds a download; unless immediate start is checked, the Add Download dialog opens first.", "开启监视剪贴板后，复制 http、https、ftp 或 magnet 链接会自动新增下载；未勾选直接开始时，会先打开「新增下载」对话框。", "クリップボード監視を有効にすると、http、https、ftp、magnet のリンクをコピーしたときにダウンロードが追加されます。「すぐに開始」がオフの場合は、先に［ダウンロードの追加］ダイアログが開きます。"]),
    ("關閉主視窗時最小化到系統匣", ["Minimize to the system tray when closing the main window", "关闭主窗口时最小化到系统托盘", "メイン ウィンドウを閉じるときにシステム トレイに最小化"]),
    ("雙擊動作", ["Double-click action", "双击动作", "ダブルクリック時の動作"]),
    ("預設下載資料夾", ["Default download folder", "默认下载文件夹", "既定のダウンロード フォルダー"]),
    ("預設分割數", ["Default split count", "默认分段数", "既定の分割数"]),
    ("額外 aria2 參數", ["Extra aria2 arguments", "额外 aria2 参数", "追加の aria2 引数"]),
    ("顯示內容", ["Show properties", "显示属性", "プロパティを表示"]),
    ("顯示懸浮窗", ["Show floating window", "显示悬浮窗", "フローティング ウィンドウを表示"]),
    ("顯示系統匣圖示", ["Show tray icon", "显示系统托盘图标", "トレイ アイコンを表示"]),
    ("顯示詳細資訊面板", ["Show details panel", "显示详细信息面板", "詳細情報パネルを表示"]),
    ("（0 = 自動，1024–65535）", ["(0 = automatic, 1024–65535)", "（0 = 自动，1024–65535）", "（0 = 自動、1024–65535）"]),
    ("（0–100，0 = 不限）", ["(0–100, 0 = unlimited)", "（0–100，0 = 不限）", "（0–100、0 = 無制限）"]),
    ("（1–100）", ["(1–100)", "（1–100）", "（1–100）"]),
    ("（1–500）", ["(1–500)", "（1–500）", "（1–500）"]),
    (".metalink 檔案", [".metalink file", ".metalink 文件", ".metalink ファイル"]),
    (".torrent 檔案", [".torrent file", ".torrent 文件", ".torrent ファイル"]),
    ("DL8 下載檔案", ["DL8 download file", "DL8 下载文件", "DL8 ダウンロード ファイル"]),
    ("DL8 原生 Windows 下載管理員（aria2 引擎）", ["DL8 native Windows download manager (aria2 engine)", "DL8 原生 Windows 下载管理器（aria2 引擎）", "DL8 ネイティブ Windows ダウンロード マネージャー（aria2 エンジン）"]),
    ("magnet 連結", ["magnet link", "magnet 链接", "magnet リンク"]),
    ("{}（Windows 使用者選擇）", ["{} (Windows user choice)", "{}（Windows 用户选择）", "{}（Windows のユーザー選択）"]),
    ("{}（預設）", ["{} (default)", "{}（默认）", "{}（既定）"]),
    ("其他程式", ["Another program", "其他程序", "他のプログラム"]),
    ("未設定", ["Not set", "未设置", "未設定"]),
    ("所有檔案 (*.*)", ["All files (*.*)", "所有文件 (*.*)", "すべてのファイル (*.*)"]),
    ("無法寫入剪貼簿。", ["Cannot write to the clipboard.", "无法写入剪贴板。", "クリップボードに書き込めません。"]),
    ("無法設定剪貼簿內容。", ["Cannot set the clipboard contents.", "无法设置剪贴板内容。", "クリップボードの内容を設定できません。"]),
    ("無法配置剪貼簿記憶體。", ["Cannot allocate clipboard memory.", "无法分配剪贴板内存。", "クリップボードのメモリを確保できません。"]),
    ("無法開啟「{}」（錯誤碼 {}）。", ["Cannot open \"{}\" (error code {}).", "无法打开「{}」（错误码 {}）。", "「{}」を開けません（エラー コード {}）。"]),
    ("無法開啟剪貼簿。", ["Cannot open the clipboard.", "无法打开剪贴板。", "クリップボードを開けません。"]),
    ("無法開啟檔案總管（錯誤碼 {}）。", ["Cannot open File Explorer (error code {}).", "无法打开文件资源管理器（错误码 {}）。", "エクスプローラーを開けません（エラー コード {}）。"]),
    ("Magnet 連結無效：{}", ["Invalid magnet link: {}", "Magnet 链接无效：{}", "magnet リンクが無効です：{}"]),
    ("「{}」必須是 {} 到 {} 之間的整數。", ["\"{}\" must be an integer between {} and {}.", "「{}」必须是 {} 到 {} 之间的整数。", "「{}」は {} から {} までの整数にしてください。"]),
    ("不支援的校驗類型。", ["Unsupported checksum type.", "不支持的校验类型。", "対応していないチェックサムの種類です。"]),
    ("不支援的網址類型：{}", ["Unsupported URL type: {}", "不支持的网址类型：{}", "対応していない URL の種類です：{}"]),
    ("校驗值必須是 {} 位十六進位字元。", ["The checksum value must be {} hexadecimal characters.", "校验值必须是 {} 位十六进制字符。", "チェックサム値は {} 桁の 16 進数文字にしてください。"]),
    ("網址無效：{}", ["Invalid URL: {}", "网址无效：{}", "URL が無効です：{}"]),
    ("請輸入校驗值。", ["Please enter a checksum value.", "请输入校验值。", "チェックサム値を入力してください。"]),
    ("請輸入網址。", ["Please enter a URL.", "请输入网址。", "URL を入力してください。"]),
    ("輸入無效（僅支援 http、https、ftp、magnet 或 .torrent／.metalink 檔案）：{}", ["Invalid input (only http, https, ftp, magnet or .torrent/.metalink files are supported): {}", "输入无效（仅支持 http、https、ftp、magnet 或 .torrent／.metalink 文件）：{}", "入力が無効です（http、https、ftp、magnet、または .torrent／.metalink ファイルのみ対応）：{}"]),
    ("分片圖", ["Piece map", "分片图", "ピース マップ"]),
    ("已下載", ["Downloaded", "已下载", "ダウンロード済み"]),
    ("未下載", ["Not downloaded", "未下载", "未ダウンロード"]),
    ("未選取任務", ["No task selected", "未选中任务", "タスクが選択されていません"]),
    ("下載中 {}　已完成 {}", ["Downloading {} · Completed {}", "下载中 {}　已完成 {}", "ダウンロード中 {}　完了 {}"]),
    ("拖放連結到此", ["Drop links here", "拖放链接到此", "ここにリンクをドロップ"]),
    ("總速度", ["Total", "总速度", "合計速度"]),
    ("隱藏懸浮窗", ["Hide Floating Window", "隐藏悬浮窗", "フローティング ウィンドウを隠す"]),
    ("aria2 回應格式錯誤：{}", ["Unexpected aria2 response: {}", "aria2 响应格式错误：{}", "aria2 の応答形式が正しくありません：{}"]),
    ("aria2 已停止運作且無法自動重新啟動，請檢查「工具 → aria2 日誌」。", ["aria2 stopped and could not be restarted automatically; check Tools → aria2 log.", "aria2 已停止运行且无法自动重新启动，请检查「工具 → aria2 日志」。", "aria2 が停止し、自動再起動もできませんでした。「ツール → aria2 ログ」を確認してください。"]),
    ("aria2 已停止運作，正在自動重新啟動…", ["aria2 stopped; restarting automatically…", "aria2 已停止运行，正在自动重新启动…", "aria2 が停止しました。自動的に再起動しています…"]),
    ("aria2c.exe 啟動後立即結束（代碼 {}）。請檢查「工具 → aria2 日誌」。", ["aria2c.exe exited right after starting (code {}). Check Tools → aria2 log.", "aria2c.exe 启动后立即退出（代码 {}）。请检查「工具 → aria2 日志」。", "aria2c.exe が起動直後に終了しました（コード {}）。「ツール → aria2 ログ」を確認してください。"]),
    ("aria2c.exe 啟動逾時，無法連線到 RPC 連接埠。", ["aria2c.exe timed out starting; cannot connect to its RPC port.", "aria2c.exe 启动超时，无法连接到 RPC 端口。", "aria2c.exe の起動がタイムアウトしました。RPC ポートに接続できません。"]),
    ("找不到 aria2c.exe。請將 aria2c.exe 放在 dl8.exe 相同的資料夾，或在「選項 → 進階」指定路徑。", ["aria2c.exe was not found. Put aria2c.exe in the same folder as dl8.exe or set its path in Options → Advanced.", "找不到 aria2c.exe。请将 aria2c.exe 放在 dl8.exe 相同的文件夹，或在「选项 → 高级」指定路径。", "aria2c.exe が見つかりません。dl8.exe と同じフォルダーに置くか、「オプション → 詳細設定」でパスを指定してください。"]),
    ("找不到自訂的 aria2c.exe：{}", ["Custom aria2c.exe not found: {}", "找不到自定义的 aria2c.exe：{}", "カスタムの aria2c.exe が見つかりません：{}"]),
    ("無法啟動 aria2c.exe：{}", ["Cannot start aria2c.exe: {}", "无法启动 aria2c.exe：{}", "aria2c.exe を起動できません：{}"]),
    ("無法套用任務選項", ["Cannot apply task options", "无法应用任务选项", "タスク オプションを適用できません"]),
    ("無法套用全域選項", ["Cannot apply global options", "无法应用全局选项", "グローバル オプションを適用できません"]),
    ("未知錯誤", ["Unknown error", "未知错误", "不明なエラー"]),
    ("找不到資源（已達最大重試次數）", ["Resource not found (maximum retries reached)", "找不到资源（已达最大重试次数）", "リソースが見つかりません（最大再試行回数に達しました）"]),
    ("下載速度過慢，aria2 已停止下載", ["Download speed too slow; aria2 stopped the download", "下载速度过慢，aria2 已停止下载", "ダウンロード速度が遅すぎるため、aria2 がダウンロードを停止しました"]),
    ("網路問題（無法連線或連線中斷）", ["Network problem (cannot connect or connection interrupted)", "网络问题（无法连接或连接中断）", "ネットワークの問題（接続できないか、接続が切断されました）"]),
    ("伺服器回應不完整", ["Incomplete server response", "服务器响应不完整", "サーバーの応答が不完全です"]),
    ("伺服器不支援續傳", ["Server does not support resuming", "服务器不支持续传", "サーバーがレジュームに対応していません"]),
    ("磁碟空間不足", ["Not enough disk space", "磁盘空间不足", "ディスクの空き容量が不足しています"]),
    ("檔案大小超出限制", ["File size exceeds the limit", "文件大小超出限制", "ファイル サイズが上限を超えています"]),
    ("未啟用續傳", ["Resume is disabled", "未启用续传", "レジュームが有効になっていません"]),
    ("檔案已存在或無法續傳", ["File already exists or cannot be resumed", "文件已存在或无法续传", "ファイルが既に存在するか、レジュームできません"]),
    ("檔案已存在", ["File already exists", "文件已存在", "ファイルは既に存在します"]),
    ("無法重新命名檔案", ["Cannot rename the file", "无法重命名文件", "ファイルの名前を変更できません"]),
    ("無法開啟現有檔案", ["Cannot open the existing file", "无法打开现有文件", "既存のファイルを開けません"]),
    ("無法建立檔案", ["Cannot create the file", "无法创建文件", "ファイルを作成できません"]),
    ("檔案 I/O 錯誤", ["File I/O error", "文件 I/O 错误", "ファイル I/O エラー"]),
    ("無法建立目錄", ["Cannot create the directory", "无法创建目录", "ディレクトリを作成できません"]),
    ("DNS 解析失敗（無法解析主機名稱）", ["DNS lookup failed (cannot resolve host name)", "DNS 解析失败（无法解析主机名）", "DNS 解決に失敗しました（ホスト名を解決できません）"]),
    ("無法啟動 RPC 伺服器", ["Cannot start the RPC server", "无法启动 RPC 服务器", "RPC サーバーを起動できません"]),
    ("FTP 指令錯誤", ["FTP command error", "FTP 命令错误", "FTP コマンド エラー"]),
    ("HTTP 回應錯誤", ["HTTP response error", "HTTP 响应错误", "HTTP 応答エラー"]),
    ("重新導向次數過多", ["Too many redirects", "重定向次数过多", "リダイレクトが多すぎます"]),
    ("HTTP 認證失敗", ["HTTP authentication failed", "HTTP 认证失败", "HTTP 認証に失敗しました"]),
    ("無法解析 FTP 回應", ["Cannot parse the FTP response", "无法解析 FTP 响应", "FTP の応答を解析できません"]),
    ("Torrent 檔案損毀或無法載入", ["Torrent file is corrupted or cannot be loaded", "Torrent 文件损坏或无法加载", "Torrent ファイルが破損しているか、読み込めません"]),
    ("Magnet 連結無效或無法取得中繼資料", ["Invalid magnet link or metadata could not be retrieved", "Magnet 链接无效或无法获取元数据", "magnet リンクが無効か、メタデータを取得できません"]),
    ("選項設定錯誤", ["Invalid option setting", "选项设置错误", "オプション設定が正しくありません"]),
    ("HTTP 標頭錯誤", ["HTTP header error", "HTTP 标头错误", "HTTP ヘッダー エラー"]),
    ("aria2 RPC 錯誤", ["aria2 RPC error", "aria2 RPC 错误", "aria2 RPC エラー"]),
    ("無法保留磁碟空間", ["Cannot reserve disk space", "无法保留磁盘空间", "ディスク領域を確保できません"]),
    ("校驗失敗（檔案內容與校驗碼不符）", ["Checksum failed (file contents do not match the checksum)", "校验失败（文件内容与校验码不符）", "チェックサムの検証に失敗しました（ファイルの内容がチェックサムと一致しません）"]),
    (".torrent 檔案（BT 種子）", [".torrent files (BT torrents)", ".torrent 文件（BT 种子）", ".torrent ファイル（BT トレント）"]),
    (".metalink 檔案（Metalink 清單）", [".metalink files (Metalink lists)", ".metalink 文件（Metalink 清单）", ".metalink ファイル（Metalink リスト）"]),
    ("magnet: 連結（BT 磁力連結）", ["magnet: links (BT magnet links)", "magnet: 链接（BT 磁力链接）", "magnet: リンク（BT マグネット リンク）"]),
    ("整合", ["Integration", "集成", "連携"]),
    ("Chrome 整合", ["Chrome integration", "Chrome 集成", "Chrome 連携"]),
    ("啟用 Chrome 整合（攔截 Chrome 下載並交給 DL8）", ["Enable Chrome integration (hand Chrome downloads to DL8)", "启用 Chrome 集成（拦截 Chrome 下载并交给 DL8）", "Chrome 連携を有効にする（Chrome のダウンロードを DL8 に渡す）"]),
    ("啟用後按「套用」或「確定」會註冊 Chrome 原生訊息主機，並把擴充功能寫到本機資料夾。擴充功能會攔截 http／https／ftp 下載與右鍵連結，直接交給 DL8。", ["When enabled, Apply or OK registers the Chrome native messaging host and writes the extension to a local folder. The extension intercepts http/https/ftp downloads and context-menu links and hands them directly to DL8.", "启用后按“应用”或“确定”会注册 Chrome 原生消息主机，并把扩展功能写到本机文件夹。扩展功能会拦截 http／https／ftp 下载与右键链接，直接交给 DL8。", "有効にして［適用］または［OK］を押すと、Chrome のネイティブ メッセージング ホストを登録し、拡張機能をローカル フォルダーに書き出します。拡張機能は http／https／ftp のダウンロードと右クリックのリンクを横取りして DL8 に直接渡します。"]),
    ("擴充功能資料夾：", ["Extension folder:", "扩展功能文件夹：", "拡張機能フォルダー："]),
    ("狀態：", ["Status:", "状态：", "状態："]),
    ("安裝步驟：\n1. 按「開啟資料夾」開啟已寫出的擴充功能資料夾。\n2. 在 Chrome 網址列輸入 chrome://extensions/ 並開啟「開發者模式」。\n3. 按「載入未封裝項目」，選擇上方資料夾（擴充功能 ID：{}）。", ["Setup:\n1. Click Open Folder to open the written extension folder.\n2. Open chrome://extensions/ in Chrome and turn on Developer mode.\n3. Click Load unpacked and choose the folder above (extension ID: {}).", "安装步骤：\n1. 按“打开文件夹”打开已写出的扩展功能文件夹。\n2. 在 Chrome 地址栏输入 chrome://extensions/ 并开启“开发者模式”。\n3. 按“加载已解压的扩展程序”，选择上方文件夹（扩展功能 ID：{}）。", "セットアップ：\n1. ［フォルダーを開く］を押して書き出された拡張機能フォルダーを開きます。\n2. Chrome のアドレス バーで chrome://extensions/ を開き、「デベロッパー モード」をオンにします。\n3. ［パッケージ化されていない拡張機能を読み込む］を押し、上のフォルダーを選択します（拡張機能 ID：{}）。"]),
    ("找不到 Chrome 原生訊息主機：{}。請確認 dl8-nmhost.exe 與 dl8.exe 位於同一資料夾。", ["Chrome native messaging host not found: {}. Make sure dl8-nmhost.exe is in the same folder as dl8.exe.", "找不到 Chrome 原生消息主机：{}。请确认 dl8-nmhost.exe 与 dl8.exe 位于同一文件夹。", "Chrome のネイティブ メッセージング ホストが見つかりません：{}。dl8-nmhost.exe が dl8.exe と同じフォルダーにあることを確認してください。"]),
    ("無法寫入 Chrome 原生訊息主機的登錄設定。", ["Could not write the Chrome native messaging host registry entry.", "无法写入 Chrome 原生消息主机的注册表设置。", "Chrome ネイティブ メッセージング ホストのレジストリ設定を書き込めませんでした。"]),
    ("無法寫入 Chrome 擴充功能檔案：{}", ["Could not write the Chrome extension files: {}", "无法写入 Chrome 扩展功能文件：{}", "Chrome 拡張機能のファイルを書き込めません：{}"]),
    ("未啟用", ["Disabled", "未启用", "無効"]),
    ("已啟用 · 原生訊息主機已註冊 · 擴充功能 ID：{}", ["Enabled · native messaging host registered · extension ID: {}", "已启用 · 原生消息主机已注册 · 扩展功能 ID：{}", "有効 · ネイティブ メッセージング ホスト登録済み · 拡張機能 ID：{}"]),
    ("已啟用，但找不到 dl8-nmhost.exe：{}", ["Enabled, but dl8-nmhost.exe was not found: {}", "已启用，但找不到 dl8-nmhost.exe：{}", "有効ですが dl8-nmhost.exe が見つかりません：{}"]),
    ("已啟用（請按「套用」或「確定」完成註冊）", ["Enabled (press Apply or OK to finish registration)", "已启用（请按“应用”或“确定”完成注册）", "有効（［適用］または［OK］で登録を完了してください）"]),
    ("無法開啟資料夾：{}", ["Could not open the folder: {}", "无法打开文件夹：{}", "フォルダーを開けません：{}"]),
    ("從 Chrome 新增下載", ["Added from Chrome", "从 Chrome 添加下载", "Chrome から追加したダウンロード"]),
    ("已忽略 Chrome 送來的異常大量下載要求；請重新載入 Chrome 擴充功能。", ["Ignored an unusually large batch of download requests from Chrome; reload the Chrome extension and try again.", "已忽略 Chrome 发来的异常大量下载请求；请重新加载 Chrome 扩展程序。", "Chrome から送られた異常に大量のダウンロード要求を無視しました。Chrome 拡張機能を再読み込みしてください。"]),
    ("複製檔案路徑", ["Copy file path", "复制文件路径", "ファイル パスをコピー"]),
    ("已複製 {} 個檔案路徑。", ["Copied {} file path(s).", "已复制 {} 个文件路径。", "{} 件のファイル パスをコピーしました。"]),
    ("複製", ["Copy", "复制", "コピー"]),
    ("啟用防爆閘（異常大量下載時暫停 Chrome 攔截與自動新增）", ["Enable burst guard (pause Chrome interception and auto-add on abnormal download bursts)", "启用防爆闸（异常大量下载时暂停 Chrome 拦截与自动新增）", "バースト防止を有効にする（異常に大量のダウンロード時に Chrome の横取りと自動追加を一時停止）"]),
    ("防爆閘：Chrome 10 秒內超過 6 次攔截會自動暫停攔截；DL8 10 秒內最多自動新增 20 項。取消勾選可停用（Chrome 歷史重播過濾仍保持啟用）。", ["Burst guard: Chrome pauses interception after more than 6 hand-offs in 10 seconds; DL8 auto-adds at most 20 items in 10 seconds. Uncheck to disable it (the Chrome history-replay filter always stays on).", "防爆闸：Chrome 10 秒内超过 6 次拦截会自动暂停拦截；DL8 10 秒内最多自动新增 20 项。取消勾选可停用（Chrome 历史重播过滤仍保持启用）。", "バースト防止：Chrome は 10 秒間に 6 回を超えて横取りすると自動で横取りを停止します。DL8 は 10 秒間に最大 20 件まで自動追加します。チェックを外すと無効になります（Chrome 履歴の再生フィルターは常に有効）。"]),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn unescape(s: &str) -> String {
        let mut out = String::new();
        let mut chars = s.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('r') => out.push('\r'),
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    /// Every `t("…")` / `tf("…")` literal used in the source files must exist in the table.
    #[test]
    fn all_used_keys_are_translated() {
        let sources: &[(&str, &str)] = &[
            ("main.rs", include_str!("main.rs")),
            ("app.rs", include_str!("app.rs")),
            ("dialogs.rs", include_str!("dialogs.rs")),
            ("settings.rs", include_str!("settings.rs")),
            ("task.rs", include_str!("task.rs")),
            ("aria2.rs", include_str!("aria2.rs")),
            ("worker.rs", include_str!("worker.rs")),
            ("actions.rs", include_str!("actions.rs")),
            ("options_dlg.rs", include_str!("options_dlg.rs")),
            ("shell.rs", include_str!("shell.rs")),
            ("ui/details.rs", include_str!("ui/details.rs")),
            ("ui/floatwnd.rs", include_str!("ui/floatwnd.rs")),
            ("ui/widgets.rs", include_str!("ui/widgets.rs")),
            ("ui/tray.rs", include_str!("ui/tray.rs")),
            ("ui/icons.rs", include_str!("ui/icons.rs")),
        ];
        let mut missing: Vec<String> = Vec::new();
        for (name, src) in sources {
            let b = src.as_bytes();
            let mut sites: Vec<usize> = Vec::new();
            for (i, _) in src.match_indices("tf(") {
                let mut k = i + 3;
                while k < b.len() && (b[k] as char).is_ascii_whitespace() {
                    k += 1;
                }
                if k < b.len() && b[k] == b'"' {
                    sites.push(k);
                }
            }
            for (i, _) in src.match_indices("t(") {
                let prev_ok = i == 0 || (!(b[i - 1] as char).is_alphanumeric() && b[i - 1] != b'_');
                if !prev_ok {
                    continue;
                }
                let mut k = i + 2;
                while k < b.len() && (b[k] as char).is_ascii_whitespace() {
                    k += 1;
                }
                if k < b.len() && b[k] == b'"' {
                    sites.push(k);
                }
            }
            sites.sort();
            sites.dedup();
            for quote in sites {
                let mut k = quote + 1;
                let mut raw: Vec<u8> = Vec::new();
                while k < b.len() {
                    if b[k] == b'\\' && k + 1 < b.len() {
                        raw.push(b'\\');
                        raw.push(b[k + 1]);
                        k += 2;
                        continue;
                    }
                    if b[k] == b'"' {
                        break;
                    }
                    raw.push(b[k]);
                    k += 1;
                }
                let key = unescape(&String::from_utf8_lossy(&raw));
                // Raw string literals r"(...)" and r#"..."# are not used with t()/tf().
                if !key.is_empty() && !TABLE.iter().any(|e| e.0 == key) {
                    missing.push(format!("{name}: {key}"));
                }
            }
        }
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "untranslated keys:\n{}", missing.join("\n"));
    }

    /// Keys looked up through variables (categories, statuses, aria2 error codes, association
    /// labels) cannot be seen by the literal scanner above; verify them explicitly.
    #[test]
    fn dynamic_keys_are_translated() {
        let mut missing: Vec<String> = Vec::new();
        let has = |k: &str| TABLE.iter().any(|e| e.0 == k);
        for c in crate::task::ALL_CATEGORIES {
            if !has(c.key()) {
                missing.push(format!("category: {}", c.key()));
            }
        }
        for s in crate::task::ALL_STATUSES {
            if !has(s.key()) {
                missing.push(format!("status: {}", s.key()));
            }
        }
        for code in crate::aria2::ALL_ERROR_CODES {
            match crate::aria2::error_code_key(*code) {
                Some(k) if has(k) => {}
                Some(k) => missing.push(format!("error {code}: {k}")),
                None => missing.push(format!("error {code}: no key")),
            }
        }
        for item in crate::settings::ASSOC_ITEMS {
            if !has(item.label) {
                missing.push(format!("assoc: {}", item.label));
            }
        }
        for root in [crate::app::TREE_STATUS_ROOT, crate::app::TREE_CAT_ROOT] {
            if !has(root) {
                missing.push(format!("tree root: {root}"));
            }
        }
        assert!(missing.is_empty(), "untranslated dynamic keys:\n{}", missing.join("\n"));
    }

    #[test]
    fn table_entries_are_complete() {
        for (key, vals) in TABLE {
            assert!(!key.is_empty(), "empty key");
            for (i, v) in vals.iter().enumerate() {
                assert!(!v.is_empty(), "empty translation for key {key:?} column {i}");
            }
        }
    }

    #[test]
    fn placeholder_counts_match_the_key() {
        for (key, vals) in TABLE {
            let n = key.matches("{}").count();
            for (i, v) in vals.iter().enumerate() {
                assert_eq!(
                    v.matches("{}").count(),
                    n,
                    "placeholder mismatch for key {key:?} column {i}: {v:?}"
                );
            }
        }
    }

    #[test]
    fn translation_lookup_and_formatting() {
        let _lang_guard = crate::i18n::TEST_LANG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // Default language is Traditional Chinese (the key itself).
        let before = current_lang();
        set_lang(Lang::En);
        assert_eq!(t("已暫停"), "Paused");
        assert_eq!(t("影片"), "Video");
        assert_eq!(tf("錯誤碼 {}：{}", &["3", "msg"]), "Error code 3: msg");
        set_lang(Lang::Ja);
        assert_eq!(t("已完成"), "完了");
        set_lang(Lang::ZhCn);
        assert_eq!(t("已完成"), "已完成");
        set_lang(Lang::ZhTw);
        assert_eq!(t("已完成"), "已完成");
        // Unknown key falls back to itself.
        assert_eq!(t("not-a-real-key"), "not-a-real-key");
        assert_eq!(tf("x {} y {}", &["a"]), "x a y ");
        // All four languages expose a native name and index round-trips.
        for l in ALL_LANGS {
            assert_eq!(Lang::from_u8(l.index()), l);
            assert!(!l.native_name().is_empty());
        }
        set_lang(before);
    }

    #[test]
    fn table_has_no_duplicate_keys() {
        let mut seen = std::collections::HashSet::new();
        for (key, _) in TABLE {
            assert!(seen.insert(*key), "duplicate i18n key: {key}");
        }
    }
}
