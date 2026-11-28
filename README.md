# rsblox

原生 Rust Roblox player client；不是 Roblox Studio。

應用程式、Android 專案、文件與工具統一放在 **[`rustudio/`](rustudio/)**。原有 rustudio 上游原始碼保留在 `rustudio/upstream/`，未修改。

```sh
git clone --recurse-submodules https://github.com/BunProject/rsblox.git
cd rsblox/rustudio
cargo run
```

如果已經 clone，先在倉庫根目錄執行 `git submodule update --init --recursive`。

## 專案配置

```text
rsblox/
├── .github/workflows/       Windows EXE / Android APK 建置
├── AGENTS.md / agent.md    開發規則
├── README.md               專案入口
├── rustudio/
│   ├── Cargo.toml / Cargo.lock
│   ├── src/                rsblox 原生應用程式
│   ├── android/            Android GameActivity 與 Gradle 打包
│   ├── docs/               功能、API、建置及參考文件
│   ├── tools/              建置及官方資源檢查工具
│   ├── upstream/           保留的 rustudio 上游專案
│   └── target/, dist/, shots/, .rsblox/  本機產物（不提交）
└── references/             本機官方客戶端參考資源（不提交）
    ├── windows/
    └── web/
```

- Connections：登入後載入真實好友、邀請、狀態與搜尋，支援邀請、接受、忽略及移除好友。
- 遊戲內容頁：點縮圖開啟完整大圖頁面，包含 About / Store / Servers。
- Avatar：原生 3D 模型渲染、旋轉與縮放，保留 2D 切換；Roblox 的 3D 模型服務目前需要登入。

- Home / Charts：使用 Roblox 回傳的集合、排序與分頁，不再內建固定遊戲或假 Continue；登入後 Home 使用帳戶探索資料。
- 齒輪選單 → Export log：匯出端點、HTTP 狀態與格式錯誤欄位，不包含 Cookie、Token 或回應本文。

- [功能、登入、執行與測試](rustudio/README.md)
- [Windows / Android 建置](rustudio/docs/BUILDING.md)
- [登入與 Avatar API](rustudio/docs/AUTH-AVATAR.md)
- [Connections 與遊戲內容頁](rustudio/docs/SOCIAL-EXPERIENCES.md)
- [官方客戶端 UI 參考](rustudio/docs/CLIENT-REFERENCE.md)
- [License](rustudio/LICENSE)

GitHub Actions 在 push、PR 或手動觸發後建置，產物在執行結果的 **Artifacts** 下載。Android 強制橫向（支援左右橫向），不另做手機直向版面；不使用模擬器驗證。

## 發佈到 GitHub

在倉庫根目錄執行 `bash rustudio/tools/publish_github.sh "提交說明"`。工具會確認暫存區為空、檢查上游子模組固定版本及遠端分支，再加入未忽略的變更、建立提交並推送目前分支；不會強制推送。提交前請檢查 `git status` 與變更內容。首次發佈與後續更新皆需 GitHub 推送權限；登入可使用 `gh auth login`。產物目前放在 Actions Artifacts，並非永久 GitHub Releases。
