# 主要玩家介面實作計畫

## 目標與順序

完成 **Profile → 遊戲縮圖詳情頁 → Connections → Avatar** 的主要內容、真實操作與導覽，再處理次要設定、About／Help、零碎視覺和其他雜項。逐項對照原版 Windows 客戶端；目前沒有宣稱整體 UI 已完全一致。

本檔是執行計畫；原版來源、比較結果與驗證範圍保留在 [UI-PARITY.md](UI-PARITY.md)。只有實作與對應驗證都完成，才勾選工作；訪客啟動畫面不能代替登入後功能驗證。

## Profile：進行中

已具備站內 Profile 入口、真實基本資料／頭像／社交數量、公開作品分頁，以及 Profile → 遊戲詳情／唯讀 Avatar 的基本返回流程。這些不是完整 Profile，也不是原版版面完全一致的證明。

### 本機帳號工具與 Windows 導覽驗證

使用者要求新增本機 token 入口，已建立忽略的 `.env`（不納入交付），以 `RSBLOX_ROBLOSECURITY` 接收其自行填入的工作階段值。新增 `rsblox-account` 的身份核對、可信任 Roblox GET、Profile essential／supplementary 唯讀 POST 查詢；原生桌面另可明確使用 `--session-env FILE`，共用既有非同步帳號事件、HTTPS／CSRF／挑戰／遮罩／session 輪替邊界，不自動寫入帳號、儲存 keyring 或更新 env 檔。離線／公開 Avatar 模式不讀取 env，預設啟動仍不自動載入 dotenv。使用者填入有效值後，已實際完成登入身份驗證及兩個 Profile 分割的唯讀請求；真實寫入與原生登入導覽仍需獨立驗證，不能把工具可讀取當成四個頁面的完成。

桌面啟用既有 eframe AccessKit，遊戲卡提供實際名稱與 Button 語意及鍵盤焦點，以供 Windows UI Automation 取得控制項而非猜點按座標。新增訪客 Profile → Rocket Arena → Servers → 使用者創作者 Profile → 公開 Avatar 2D → Escape 逐層返回的 Windows 實體滑鼠／鍵盤流程與圖像／結果紀錄；公開來源前置資料缺失明記 inconclusive，不把啟動畫面、編譯或腳本存在當成流程通過。這不是原版 Windows runtime 的逐像素比較，也不新增 WebView 操作／裝置測試。

本機原版／備用字型各130項通過、15項有意略過；Linux／Windows all-target 與 Android arm64 library Clippy、Linux雙 binary 建置、19項來源解析測試通過。新工具 help 與空值拒絕實際執行通過；env 格式／實際檔案讀取／錯誤不含憑證／過期匯入事件／離線隔離及原生語意樹有直接回歸。有效帳號身份及 Profile 兩分割已取得實際唯讀服務證據；Windows user1 訪客點按／逐層返回已在3002581取得實證；Inventory／Favorites contextual版 cf68d2b 的 CI已成功，WebView操作仍由使用者驗證；新有序主內容版本的交付、完整登入／真實寫入仍需各自證據，不用這些本機檢查冒充。

已授權原生 Linux 啟動另取得非空 About、穿戴資料／圖片及 populated Following 列表；僅算指定路由啟動畫面，不算點按／返回／分頁／跨帳號端到端。實際資料揭露 games API description 為 null，以及匿名受限作品的 id/root0／genre null placeholder：已修正 catalog／detail 入口 nullable 型別，Profile 精選與詳情 metadata 改沿用目前已授權 session，匿名仍不虛構受限作品，詳情拒絕 root0。換帳號清除 actor-scoped metadata／圖片／列表／游標／收藏，舊 channel 丟棄並以新檢視者重載，保留 route／tab／scroll 身分。修正前兩個 description 回歸確實失敗，修正後批次及詳情／帳號清除測試通過；原生現有三張作品卡不再整組解析失敗。該畫面的暗色 Roblox 標誌起初被誤判為 loading／unavailable；後續實際 icons 回應為 Completed，下載的420px CDN 圖確認是服務提供的預設作品圖，不是自訂作品圖片或完整圖片政策驗證。非拉丁標題仍有缺字；私人人物資料／原始 PNG 只留本機忽略目錄。

後續已實際以 Linux 滑鼠／Escape 操作自己的 Following → 他人 Profile → 公開 Avatar 2D → 返回，再讀取他人的 Connections、捲動並點 Load more。追加後舊可見列區域逐像素不變，新列出現在其下方；返回順序恢復到他人主頁、自己的 Following、自己的主頁，服務停用的 Followers 點按不導覽。首次 helper 後續因非原子命令檔競爭中止，不能算全程正常退出；已改用原子發送。這不代表三種列表全政策／跨帳號或寫入完成。

另補上實際服務提供、先前被略過的 EditAppearance／subActions：Edit Avatar 回到自己的 editor，Switch Avatar 進既有 Characters，保留自己的草稿／avatar／rules／generation；依服務順序顯示選單，未知項不顯示，disabledReason 停用，缺席／null subActions 不使整份回應失敗，不再重複自己的 Edit Avatar 入口。該階段 Edit Emotes／Edit Background 停用；後續 Edit Emotes 已接原生配置（見下方紀錄），Edit Background 與原版 chooser／sheet 仍待完成。新回歸修正前確實失敗；124項與跨平台 Clippy 通過。另一實際已授權 Linux 流程已點 Edit Appearance → Switch Avatar → Characters → Escape 回同一 Profile 並正常關閉0；其二進位早於最後 optional/null schema 調整。未套用角色／寫入帳號，3D 仍 HTTP403，不能宣稱 Avatar 完整可用。

Windows run46653921056 兩個建置成功，正確700×600原生視窗／真實遊戲卡點按／退出0已成立，但創作者 Hyperlink 查找仍為 inconclusive；畫面實際已有 By Roblox，不能當成完整導覽成功。下一次 run46657298968 的診斷又因 .NET 未提供 ProviderDescriptionProperty 失敗，已移除該非必要欄位，保留角色／實體輸入／退出斷言，等待實際樹資料定位問題。

run46661642968 取得實際樹後，確認 By Roblox 被註冊成 ControlType.Text；直接回歸也重現 egui 的 Label 而不是 Link。原因是 egui0.36 的可選文字繪製覆蓋 Link 語意。現於 User／Group 創作者繪製後恢復 Link，保留文字選取及原有站內人物／群組網址行為，未知類型仍為純文字；Windows 的 Hyperlink 與真實點按斷言不放寬。125項／兩種字型與三平台 Clippy 通過，下一次 Windows 執行才可驗證完整鏈路。

後續已授權 GET 另確認 Avatar v2 有獨立的 emotes 清單，v1/emotes 回傳實際 assetId／assetName／position，不能把 EmoteAnimation 當普通穿戴 asset 或衣物頁替代。原版 EditEmotes 是 AvatarEditor 下的獨立 route；當時輪盤位置、預覽、儲存／讀回與政策待實作；現已補原生配置與儲存後驗證邏輯，動畫／政策變體及實際存檔驗證仍未完成，尚未寫入帳號。

`a975473` 的 run46665313348 已通過創作者 Hyperlink 查找，但實體 Servers 點按後未找到 Other Servers，退出0；不算完整流程成功。腳本新增點按前後畫面、分階段 UIA 樹、實際控制項邊界／可見交集／滑鼠點位及失敗診斷，保留原本所有斷言，等待執行資料定位原因。

另以`a975473` 原生執行檔（SHA256 `e61138981d020e806ee131219cb2408c48c4b79922ae5943385ccb11374920ae`） 實際驗證本人 Edit Profile → About，Ctrl+A／Backspace 只清除本機草稿，Escape／重開恢復原有簡介；Display Name 的 Clear 顯示0/20、最少3字錯誤及停用 Save，Escape 返回原 Profile 後姓名／簡介未變。再以真實點按進入本人受限作品、由快速設定開帳號管理並本機登出，詳情留在原 About 路由，原作品標題／創作者／內容／統計及已收藏狀態清除，訪客重載為 Experience not found；返回 Profile 後不再有本人編輯入口。程式正常退出0，原 env 的獨立身份讀取仍成功。僅證明此 Linux 帳號→訪客轉換與未儲存草稿路線，不是雙帳號、Windows／裝置或帳號寫入驗證。

新一輪實際3D讀取揭露另一個主操作問題：描述檔的 OBJ／MTL／texture 是各自的 opaque CDN identifier，沿用描述檔 shard 會403；按完整 identifier 的 XOR 規則各自定位後為200。接續原生執行又重現匯出頂點含 RGBA、但 tobj 不支援且 OBJ 沒有 mtllib 宣告；已在解析入口移除本 renderer 不使用的頂點色擴充並接上描述檔提供的材質，保留既有來源／容量／幾何限制。兩種字型各126項通過，三平台 Clippy／Linux binaries 通過。實際本人 Profile → Edit Appearance → Edit Avatar 已顯示帶貼圖的已儲存3D模型，滑鼠旋轉／滾輪縮放有效，Reset view 對預覽區逐像素回復；切2D及 Escape 返回原 Profile、正常退出0。未按任何帳號 Apply／Redraw／Save；不代表草稿即時變形、emote播放、照片／背景、他人3D或 Windows／裝置已完成。

run46669057329 已保留正常退出0及 failure frame/tree，但在 Servers 前的診斷因 live BoundingRectangle 為空而呼叫 ToString 失敗；現改以字串轉換保留缺失值，不放寬實際點按幾何／角色／內容等斷言。Servers 點按原因仍待新執行資料。

`01c6141` 的 run46675445689 已取得完整診斷，Servers 取樣邊界 y596、最終樹 y552，記錄點位落在最終按鈕下方，仍失敗／退出0。畫面亦重現載入 spinner 的 Ui::put 把 hero 後方游標拉回中央、摘要與 hero 重疊；新增直接回歸確實先失敗，現改只繪製 spinner、不改 layout，loading／單張已載入圖片的 footer 邊界完全相同。Windows 點按另要求250ms前後邊界相同、垂直可見至少32px或完整較短控制項，再發實體輸入；不放寬角色／內容／返回／關閉等斷言。兩種字型各127項通過、三平台 Clippy／Linux binaries 通過；完整 Windows 路線仍待新執行。

另以已發佈 `01c6141` 實際在本人穿戴清單移除一頂帽子（僅本機草稿），經 Following → 他人 Profile → 唯讀3D後，返回並重開本人 Avatar，原未儲存草稿與本人已儲存模型仍保留；穿戴清單區域逐像素相同。實際 Discard changes 恢復帽子、Apply／Discard 停用，再返回原 Profile 並正常退出0。未按 Apply／Redraw／帳號寫入；此例證明他人3D與自己的草稿隔離，不是雙帳號或草稿即時3D變形。

`426899a` / run46857026157 的實體 Servers 選擇及 Other Servers 節點已成立；但後續 By Roblox 點按未進入 Profile、退出0，仍不算完整成功。Servers 圖只看到已選分頁、內容仍在折線下方，不能當成可見伺服器清單驗證。創作者 Hyperlink／邊界已正確；現於 SetCursorPos 後等待200ms並保留每次按下前的真實 hover 圖（egui-winit 的按鍵事件使用最後 CursorMoved 位置），另在 Servers 擷取前實際捲入內容；尚不宣稱這已證明單一原因或修通全程。

`3002581` / run46859606565 已核對實際 navigation.json 為 passed／退出0及15張流程圖：訪客 Profile → Rocket Arena → Servers → By Roblox Hyperlink → 創作者 Profile → 真實2D Avatar，再逐層 Escape 回創作者／原 Servers／原 Profile。Other Servers 標題已可見；返回的伺服器內容區逐像素相同。此例兩個 Profile 都是 user1，不能外推不同人物 Windows 歷史、登入寫入、Windows3D、伺服器列或原版 runtime／裝置。Android job 亦成功；新 Inventory／Favorites 尚待自己的 CI 交付。

實際服務回傳的 ViewInventory／ViewFavorites 原先被當成 Other 而略過。已對照原版 #2420／#47554 的 GenericWebPage 庫存網址，以及 #47595 的 favorites#!/places 目標，桌面 contextual 現沿用既有 private ProfileBrowser 接上原網址／標題／目前 session；不開外部瀏覽器。訪客走既有登入，Android 保持停用；新的兩個頁面保留巢狀來源及本人 Avatar，關閉／帳號／可見性邊界沿用既有邏輯，不誤觸 Username 專屬讀回。控制項回歸先因標籤缺席失敗、後通過；覆蓋服務順序、平台、登入、他人目標及無寫入／捲動／帳號替換，既有 nested controller 回歸亦覆蓋新路由且不建立 WebView。兩字型各128項、三平台 Clippy／Linux binaries 通過。依交接未新增或執行 WebView 操作／原生／裝置測試，不宣稱網站操作與所有政策已驗證。

`cf68d2b` / run46861823294 兩個建置成功，另已核對其實際 navigation.json 為 passed／正常退出0，原本的 Windows user1 訪客實體導航回歸保持通過；這不算 Inventory／Favorites 網站操作或新主內容版本的交付驗證。

原版 #47556 的 InventoryContainer 讀取 Inventory.assets、保留服務參照順序並連到商品詳情；#47594／#47598 從 FavoriteExperiences.experiences 讀取並以 Favorites 標題呈現，沒有列時不產生區塊。原先 GUI／帳號工具都未請求這兩個主內容元件；現共用同一唯讀 request body，納入兩者的有序分割合併／完整成功後移除／帳號清除。重用原有商品與作品批次 metadata／圖片快取，不把 Inventory 混進穿戴列或 Favorites 混進精選作品；Inventory 保留參照順序，穿戴仍採原本售價／ID排序，兩種作品各自保留參照順序與獨立橫向捲動。分割更新增加 metadata revision，拒絕同帳號較舊回應；失敗仍保留成功快取。個別列沿用站內商品／遊戲詳情與返回；桌面 View All 沿用已接上的原版 Inventory／Favorites 私密頁，未建立或測試 WebView。直接控制項回歸先因 Inventory 缺席失敗，現覆蓋篩選／順序／導覽／返回／空元件隱藏／登入／過期 metadata，並修正兩個舊測試中參照與 metadata 不一致的 setup，沒有放寬原導覽斷言。

實際已授權 supplementary 查詢提供非空 FavoriteExperiences、未提供 Inventory。原生 Linux 二進位 SHA256 `63a0daa1b9e48b3c803e0e02395b7d952405d0a71cb60bf208d24c2834031132` 顯示實際四張收藏作品卡（三張自訂圖片、一張服務預設圖），可點進第一張作品的實際詳情／已收藏唯讀狀態、切下一張真實媒體、選 Servers 並看到兩列實際人數／其中一列 ping。Escape 回到 Profile 後內容區 `(96,302,1380,951)` 逐像素相同；實際縮至700×600後仍可看收藏列，Shift＋滾輪能橫向到第四張。正常關閉退出0。兩字型各130項、三平台 Clippy／Linux雙 binary／19項來源解析通過。未切換收藏狀態、未加入伺服器或寫入帳號，不外推 Inventory 非空服務／原生流程、Windows新元件、裝置、所有政策或原版像素一致性；私人回應／圖僅留忽略目錄。

### 本人 QR code 與實際政策

已確認原版 #26388／#26389 的 QR networking 只向 sharelinks get-or-create-link POST `{linkType:"Profile"}`，#26573 從 ShareUrl.shortUrl 取編碼內容；沒有 viewed-user ID。#26605 的 QR 區保留304px容器、200px碼與24px padding，#26596 把本人頭像置中、姓名置於碼下。現將服務提供的 QrCode 接到原生本人頁，沿用目前 session／HTTPS／CSRF／challenge 邊界，使用高錯誤修正與四模組 quiet zone，不以靜態人物網址取代服務連結。僅在使用者實際開啟且 EnableProfileQrCode 為真時送出請求；政策未知／失敗不推定啟用，失敗可重試，返回／主導覽／帳號變更會清除圖與過期回應。離開 QR 前往作品會以原 Profile 作為返回目的地，避免回到已關閉的 QR instance；本人 Avatar 草稿與原 Profile scroll／nested origins 保留。

本次授權唯讀資料確實同時提供 QrCode 與 EnableProfileQrCode=true，而 ProfileShareLinkEnabled／ProfileCopyLinkEnabled／FriendCodeQrCodeScannerEnabled 皆為 false；沒有因 ProfileShareEnabled=true 而開啟分享／複製／相機功能。未替帳號呼叫 get-or-create-link。137項／兩字型通過，三平台 Clippy及 Linux雙 binary 通過；回歸涵蓋本人／他人／登入、政策、Back／Escape／作品返回、同 ID 新 session／登出／過期圖片與錯誤。獨立 ZXing 解碼器成功讀回實際 Rust encoder 的200px測試圖，含白／黑／棋盤中央頭像遮罩；這不是實際分享連結的目標、跨裝置掃描或 native QR 頁面端到端證據。真正帳號鏈結建立／解析、所有分享與掃描政策、原版旋轉圖塊／視覺／在地化仍未完成；未新增 WebView 操作測試。

有序集合版本 d45dd2d 的 run46868081314 已完成兩個建置；下載並核對 navigation.json 為 passed／退出0／fallback，仍僅代表原 Windows user1 訪客導覽，不是新登入集合或 QR 操作驗證。QR版本 c3b2f7e 的 run46877723726 隨後亦兩工作成功，實際 guest navigation.json 為 passed／退出0／fallback；22張啟動與15張導覽圖的解碼／尺寸／雜湊、五次實體點按及 Servers 返回區逐像素相同皆核對。雙 Windows x64 EXE／空 session範本／告示／六字型雜湊／無散裝字型，以及 APK v2／16KB／arm64／SDK28／target35／橫向已獨立檢查；兩包及 APK內皆含 QR MIT告示。檢視的窄 Profile 為真實 catalog429，Servers圖只有標題，不冒充伺服器列。dist已同步這組 c3b2f7e 套件，記錄於 profileQrBuildVerification；仍不是 native QR或真實鏈結操作的端到端證據。

### Profile 照片前置：真實未儲存 Avatar 預覽

原版 #46480／#46481／#46573 的照片儲存使用 Closeup／FullBody、emote、FOV／Y rotation／distance，且只在 NoPromptApplyProfileConfiguration 成功後刷新，不能以裁切已儲存模型替代。已先打通目前本機 Avatar 草稿的真實 render：固定 POST avatar/v1/avatar/render，以實際 asset／meta、RGB、scale、rig 分別請求3d／2d，沿用既有 bounded CDN／OBJ／MTL pipeline；另提供固定唯讀 avatar-preview CLI，不開放任意 POST。350ms debounce、不重送未變更草稿、相機保留、過期成功／錯誤、同 ID 新 session、他人隔離及 Discard 皆有直接回歸；載入 spinner 原本讓下方控制項由410px跳到224px，已以失敗前／通過後測試修正，2D 維持正方形。

實際 Linux 二進位 `f4d445df00f0f1438a33b2c1555f88475579444f50c94942df3fcd22f210076d` 從 Profile 點 Avatar，僅本機移除帽子後已呈現真實2D／3D草稿；實體旋轉／縮放改變模型，Reset 逐像素還原草稿區 `(112,234,480,665)`，Discard 逐像素還原原本2D／3D、帽子與未儲存狀態。前後完整 Avatar服務讀回相同，退出0。中間一輪真實429保留為錯誤證據，不當作成功；服務恢復後再實際重試通過。未按 Apply／Redraw／照片Save，也未操作WebView。兩種字型各141項、三平台 Clippy／Linux雙binary／19項parser通過。照片相機／表情／真正存圖、背景、各body／refinement變體、Windows登入預覽、裝置與完整原版行為仍未完成；本機證據不外推其他平台。f1d9987的run46888071625已雙工作成功；22啟動圖／15導覽圖的解碼、尺寸、雜湊與退出狀態，以及實際guest report passed／退出0／fallback／五次實體點按已核對。早期servers圖仍在wheel移動，改以離開前實際click-3-hover圖比返回區，除By Roblox hover底線140像素外皆相同；不是無條件逐像素一致。已檢查雙x64 EXE／空範本與工具告示／六字型雜湊與無散裝字型、APK v2／單簽章／ZIP16KB／兩個arm64 ELF的LOAD0x4000／SDK28／target35／sensorLandscape0x6，dist同步這組已核對bytes；記錄在avatarDraftBuildVerification，不代表Windows登入草稿預覽。

### Profile Edit Emotes：真實配置與獨立草稿

接上原版 bundled21#46342／deferred22#5128 的 Edit Emotes 入口，仍依服務 action／本人權限／disabledReason 決定可用；不是轉到無法穿戴的 EmoteAnimation 服飾項目。原生 editor 顯示八格、實際已裝備及擁有的表情，沿用庫存／分頁／縮圖／重試；可在本機配置／移除、單獨 Save／Discard、Back／Escape 保留草稿，不替換自己的 Avatar／rules／generation 或服飾／body 草稿。

GET v4/avatar?selectionTypes=3 取得實際配置；使用者 Save 才 PATCH v4/avatar，只送 UpdateEmotes 與完整 emoteRequestModels。僅在 success:true、無 invalidEmotes 且重新讀回 slot／asset 配置相同時成功；拒絕／讀回不符保留草稿，驗證失敗停止後續儲存。相同 ID 新 session／舊成功失敗、空配置、metadata 更名及服飾草稿隔離有回歸。重讀原本使 Slot8 由491px移至519px並刪掉已載入卡片，已以先失敗後通過的測試改為保留內容、固定 loading 幾何及停用寫入。

實際 Linux binary `ce850c5a9a6ade6ce74fafe3a62a4e168ab66e6408b6042fc11dbedbf5bf5bbe` 以實體滑鼠從本人 Profile 選單進入、移除／重讀／返回／重開保留，選擇擁有表情配置空格，另建立本機 body 草稿；重開後兩項皆未儲存，Discard emotes 只清除表情草稿，body 草稿仍在，再單獨 Discard body。寬版還原 `(520,380,1410,650)`、重讀保留 `(520,470,1410,650)`；700×600 捲動／選格／移除／Discard 還原 `(96,86,650,270)`，均逐像素核對，窄版範圍排除 hover 會改變的 scrollbar。前後完整 Avatar model／configurations 相同，退出0；未按 Save emotes／Apply／Redraw／照片 Save，未操作 WebView。兩種字型各145通過／15有意略過，Linux／Windows／Android Clippy、Linux雙binary及19項parser通過。實際存檔、表情 pose／動畫、原版 wheel／sheet、其他帳號及裝置仍待驗證；照片／背景與完整四頁目標未完成，422aa73的Windows／Android run46905628312已成功並獨立核對交付；dist已同步這組bytes，詳見profileEmotesBuildVerification。

### Profile 照片：唯讀協定與本人原生骨架驗證（未接產品介面）

實際 render 對照已否定三種候選相機／emote 欄位位置：baseline 與三組參數均 Completed／420×420，但 SHA256／像素全部相同，不能接成會動的預覽。已另唯讀下載本人14項真實外觀；服務給出 contentdelivery.roblox.com／HTTP gzip，維持 HTTPS443、無 user info／redirect／session 轉送及壓縮／解壓各16MiB限制。預設 DynamicHead delivery 只有舊 SpecialMesh，改用固定唯讀 assets/batch 的 avatar_meshpart_head 才取得實際 R15 MeshPart／FaceControls；前後 Avatar相同，未存帳號設定。

隔離研究直接解碼 pinned Windows Player 的真實 R15 骨架，沿用未修改 upstream 的 dress／animation runtime／Rig solve；Studio-only locator 拒絕 Player layout 後沒有偽造安裝目錄，也未接受 blocky fallback。已將全部15個 body/head mesh引用與本人實際來源逐一比對，Hello 動作於0／0.5／1／1.5秒得到兩兩不同的解算姿態；15 Motor6D、5個實際配件、每次21個解算部件。這只是本機解碼／組裝／姿態前置，不是帶貼圖／蒙皮／臉部的照片預覽、相機／儲存、Windows登入、裝置或原版runtime端到端。研究 binary SHA256 `80ac61d9e630623fa6146749e6d75652dc2eca133d2a771c8c6934c3cd6ea380`；原始資料／模型及證據保持 ignored/private，詳見 AUTH-AVATAR。當時產品程式碼與 dist 仍為已核對的422aa73，未新增假可用入口，未操作 WebView。

接續的隔離研究已沿用未修改 upstream `Game::sync_draws`／renderer／服裝合成／skin-FACS 輸出真正帶貼圖影像：唯讀下載58個實際參照資源（3,485,148 bytes），Hello 的四個時間點各輸出512×512 Vulkan／llvmpipe畫面；每張20個已載入帶貼圖網格、14個服裝合成、pending0，32,318–33,101色，兩兩相差114,618–142,795像素。不是只以 draw 呼叫或姿態 JSON 判定成功。

原生 compositor 的 Studio-only 查找起初使14項持續 pending；後來取得真實官方 Studio version-7f4fdf0456f844a4 的 avatar／scripts套件，正規化 Windows ZIP反斜線並解出255個實際檔案。其 R15模板及三個 compositor mesh 與 pinned Player 逐 byte相同；未偽造 scripts資料夾或安裝標記。另以 pinned Player 真實 studs.dds 補上 renderer需要的資源路徑，消除缺檔警告，四張 Avatar圖雜湊不變。這是私有資源子集，不是已執行原版或 Studio 的證據。

本人真實動態頭帶65骨骼／FACS；本機 JawDrop=0.8 改變5,424個 triangle corners中的3,006個。另做只顯示真實 Head的局部診斷（其餘本人部件明確設為透明），近拍改變7,555像素，reset同時精確恢復幾何與全圖。完整外觀僅12像素改變，未用這個微小差異冒充臉部驗證。這不證明 Hello臉部動畫、全部控制項、比例或原版相機正確。

最後完整 saved Avatar 讀回相同；無帳號／照片儲存、QR建立、WebView操作或裝置測試。研究 binary SHA256 `57f5ec0055576627c547491b2997bfed681bd50dcf8f1a17a8fe3b8a6d324ff1`，render report `debca7f7e60cfe6b76cb92cb2b66f9f2f82940917842b9638ba33e0dff742fab`；私有影像／模型／URL不發佈。**尚未整合產品照片頁**，Closeup／FullBody、相機／frame、草稿／Back／帳號隔離與 accepted-only照片儲存仍須完成；當時產品 source／dist仍422aa73。

### Profile 照片：產品端原生資源載入（照片介面仍未接上）

已將真實外觀／R15動態頭／模型清除可執行 scripts／原生 dress／mesh、texture、衣物參照與版本化 cache接入產品 `avatar_photo_assets.rs`；桌面唯讀 `photo-avatar [EMOTE_ID]` 可準備本人外觀並讀取已裝備表情的實際動畫，只輸出節點／關節數，不冒充照片預覽。缺少資源時由官方版本服務取得真實 avatar與PlayerScripts子集，在自動清理的 staging解壓、驗證後才移入安裝位置；不偽造資料夾。CDN傳輸不轉送 session，共用匿名連線池；保留 HTTPS443／來源／容量限制，補實際 ZIP Windows路徑及 scripts清除回歸。

最終產品 binary 在全新隔離HOME、無資源覆寫／明確缺失API dump下，於4.89秒成功安裝255個真實檔案、組裝本人219個節點／15個 native joints並讀出1,188個動畫節點，退出0且staging已清除；完整 saved Avatar與env皆未變。早期兩次傳輸失敗仍保留，不當成功。兩字型各147通過／15有意略過、Linux／Windows all-target與Android API28 Clippy、雙binary及19 parser通過；Windows交叉編譯已換實際Clang19.1.1通過，未修改upstream或繞過MSVC STL版本檢查。這不是產品viewport／pose／相機／儲存證據，先前真正帶貼圖／FACS影像仍屬隔離研究；照片主頁／草稿／Back／帳號隔離與accepted-only存圖繼續進行，四頁整體目標未完成。接續已獨立核對CI47114532771的22張啟動／15張實體導覽圖、兩個PE、notices／template／字型來源、APK v2簽章／ZIP與ELF16KB／SDK／landscape；dist已替換為7b661b5的這批bytes，尚不含較新的定格／相機計算。

### Profile 照片：原版定格與 Closeup 取景計算（介面仍待接上）

已依 pinned Windows Thumbnailing/EmoteUtility #3545 的索引規則選取真正 ThumbnailKeyframe，不把27誤當27/30秒，也不重排 clip：本人 Hello 第27個 keyframe 的 Time為1.094秒。產品沿用實際 native Rig 解出15個 joint transforms／21個部件，套用該格2個 NumberPose臉部控制；無顯式預設屬性時漏套臉部通道的回歸已先失敗再修正。切換／清除姿勢會重設舊 Motor6D、Bone與臉部通道。

Closeup 計算已依原版 #46493／#46495／#46497與 Thumbnailing Camera／CFrame／CharacterUtility：從實際 Head朝向及頭部配件包圍盒取景、在頭底裁去垂掛配件、排除背部等非頭部配件，使用1.1邊距、70度 viewport與真正cutout FOV／偏移，並限制距離0.5–2.5／旋轉±60度。針對索引／default／無序time、姿勢求解與臉部重設、配件裁界、非置中投影與clamp測試通過。實際唯讀 CLI確認同一外觀與session檔未變；這只證明產品定格／矩陣計算，仍不算已渲染照片頁、FullBody、互動相機、返回／草稿隔離或照片儲存完成。

### Profile 照片：原生編輯頁與草稿導覽（真實存檔仍待驗證）

桌面 Edit Profile Picture 已接實際 native rig／材質／衣物／skin、原版 authored thumbnail pose、擁有表情的圖片／分頁／重試、圓形 Closeup、二次曲線縮放、旋轉與獨立照片草稿。儲存只送 Closeup／FullBody 兩項 UpdateThumbnailCustomizations，必須 accepted 且 fresh readback 相符才更新 baseline／刷新 Profile；驗證失敗保留草稿並鎖定 Save 至 Reload。原版 activeView／title-back 與 legacy 入口變體、frame／背景、各 rig／動畫／政策與實際 accepted save 尚未完成；不把這次頁面接線勾成完整 Profile。

實際 Linux 以四個擁有表情、15px→45度拖曳、滾輪／Reset／Reload、700×1000直向／700×600橫向與控制區捲動、Keep editing／Discard 返回驗證。Reset 取景區逐像素一致；Reload 保留鏡頭／pose，但有68像素差異，不宣稱完全相同。另先重現第二次 Escape 無法關閉確認框，回歸先失敗再修正，修正版 native 已確認關閉且草稿不變。兩輪退出0，完整 Avatar、v4 configuration、thumbnail customizations、binary／source 與600權限env前後皆相同；使用隔離HOME、無資源覆寫、明確缺失API dump。最新返回流程 binary為129a1f89…，私有 verification 保留各 source hash。兩字型各161項／15有意略過，其中10項照片控制器／輸入測試；沒有按照片Save／PATCH、操作WebView或驗證實機。已核對的 dist 仍為7b661b5前置資源包，不包含新照片編輯頁。

後續原版核對：bundled21 的 #46653／#46729／#46996 表明新 EditProfileImage 依 FFlagEditProfileFramesEnabled／mode 使用 emotes、combined、frames 與 title-back；不能把 legacy ProfilePictureEditorEmotes／Camera 當唯一必要兩步。Thumbnailing3545 的 #70／#73 則只對 R15 清臉／載入表情。照片準備現在保留原有 rig 類型，R6 不套用 R15 joint／face channel、不下載無用表情；Default 選擇同步排入既有控制器，不額外開背景執行緒。R6 通道回歸先以實際1／1對預期0／0失敗，修正後兩字型各163項／15略過、17項照片相關測試、三平台 Clippy／Linux與Windows雙binary／19項parser皆通過。新 Linux R15 native 輪次確認 Hello 有87,553變動像素、Default 返回僅22像素各通道最大差1（不宣稱逐像素一致）、15px→45度、第二次Escape保留草稿與Discard返回；退出0，完整帳號設定與env未變。這不是實際 R6 帳號、R15升級提示、mood／tool／CurveAnimation、實際Save或原版完整入口的驗收。


### 當前執行項目：社交列表與連續瀏覽

- [x] 服務允許操作的 Connections／Followers／Following 數量可開啟對應列表；未知／禁止狀態保留真實數量或 `—`，但不提供點按。
- [x] 沿用既有 Connections API、人物資料和 CDN 頭像載入，保留服務回傳順序與游標。
- [x] 未登入時提供登入入口，不把尚未取得的列表顯示成「沒有資料」；API 錯誤不轉成零或空列表。
- [ ] 以已授權帳號完成三種列表實際讀取、權限限制、分頁及帳號切換的端到端驗證；目前仍未取得這項證據。
- [x] 處理載入、空列表、錯誤、重試、分頁及頭像不可用狀態。
- [x] 點列表中的人物能進入其 Profile；返回能還原原本的 Profile、分頁和列表，而非跳回首頁或形成返回循環。
- [x] 切換列表／人物／帳號時，丟棄過期回應並清除前一帳號可見的列表資料。
- [x] 驗證實際控制項、寬／窄版、登入提示和導覽回歸；另外記錄登入後端到端驗證是否取得證據。

本輪已接上登入 session 的實際 API 路徑，沒有建立替代資料。原版／備用字型測試各 69 項通過、10 項有意略過；其中連續人物瀏覽、真實指標點按、返回捲動位置、列表順序／去重、過期回應與帳號資料清除均有回歸測試。原生 Linux 寬／窄視窗已操作並檢查三種列表登入提示與 Escape 返回。匿名實際請求回傳 friends/find 403、followers／followings 401，因此這些啟動畫面不算登入後成功讀取的證據。
Windows／Android 建置 [46232589302](https://github.com/BunProject/rsblox/actions/runs/46232589302) 已通過，18 張 Windows PNG 尺寸／雜湊／退出狀態、六個原版字型雜湊與兩個安裝包已獨立核對。兩種字型的窄版 Followers 畫面均已檢查：顯示登入入口，同時如實呈現 followers 數量的 HTTP 429。這些是 Windows 啟動畫面證據，不是 Windows 點按流程或登入後社交列表的驗證。

### 當前接續：原版 ProfilePlatform 資料、元件與操作條件

- [ ] 串接原版 `POST apis.roblox.com/profile-platform-api/v1/profiles/get`，依 `componentOrdering` 和實際回傳元件補齊主內容，不用固定區塊冒充所有原版狀態。
- [x] 接上原版 header（最初採 header-only，現併入有序內容請求），使用實際 primary name／username、verified 狀態與三種數量，沿用既有匿名／登入 transport、安全診斷及回應上限。
- [x] 接上 `isFriendsCountEnabled`／`isFollowersCountEnabled`／`isFollowingsCountEnabled`：明確 false 禁止點按，未知 header 顯示 `—` 並停用；依原版 #47143，缺席 enabled key 才採用 true。額外平台政策／變體仍需後續對照。
- [ ] 依原版與服務共同允許的 Actions／contextual 操作接上真實行為、登入入口、不可用與確認狀態；不把單一 compiled flag 或服務 action 字串當成所有執行變體的證明。
- [x] 依實際 Actions 順序呈現主要按鈕與 contextual 選單；入口接受實測的平面／分組清單，未知動作不冒充可用控制項。
- [x] 接上實際 EditAppearance／optional subActions 選單與 disabledReason：依服務順序，Edit Avatar 沿用自己的 editor，Switch Avatar 進既有 Characters；保留自己的草稿與既有 Profile 返回，未知項不顯示，不重複本人入口。
- [ ] 補全 Edit Emotes 的 pose／動畫與實際存檔驗證、Edit Background 的目的頁與操作、Switch Avatar 原版 chooser／sheet／權限，以及已授權角色套用；Edit Emotes 已接原生八格配置／獨立草稿，Edit Background 仍停用，Characters 導覽不代表已套用角色。
- [x] 接上請求、接受／忽略／移除、封鎖／解除封鎖的實際 session API 路徑；Profile 的 request origin 為 UserProfile，Connections 搜尋保留 PlayerSearch。
- [x] 寫入期間停用重複操作與重新整理；僅在 API 成功後顯示成功並重取 Profile，切換帳號清除並丟棄舊成功／失敗回應。
- [x] 未登入操作開啟既有登入視窗；Block 先確認，Cancel／Escape 不寫入且不離開 Profile；Pending／CannotAddFriend 保持停用，自己的 Avatar 入口不重複且保留各分頁導覽。
- [x] 接上自己帳號的 Edit Profile → About 編輯 → Save／返回：使用原版 Users GET／description POST，保留失敗草稿，成功後重取 Profile；訪客導向登入、其他帳號無編輯權，舊帳號／舊編輯頁回應不會覆蓋新狀態。
- [x] 接上 Display Name 站內編輯：原版 3–20 Unicode 字元計數與 500ms 驗證、實際 Users validate GET／display-names PATCH；只在 accepted result 後更新名稱，保留失敗輸入，忽略舊字串／舊頁面／舊帳號回應。名稱快取不替換 session，帳號／Avatar 顯示共用更新而不重設草稿。
- [x] 桌面 Username 入口讀取實際 auth price／free-change 與 economy balance；不足時顯示實際差額，足夠才進原版 account-info `?changeusername` private embedded route，不收集密碼或開外部替代頁。Back／Escape 返回後驗證 WebView cookie 仍屬同帳號，才承接輪替 session 與實際名稱；關閉本身不算成功。
- [x] 同一 session 的已接受名稱 metadata 同步目前／歷史中的本人 Profile，不清除商品層級、捲動、計數或 Avatar 草稿；請求名稱快照避免較晚的舊 Header 覆蓋新名稱，保留 username-role／服務自訂 primaryName，明確刷新後仍採新服務值。
- [x] 接上服務提供的 EditAlias → 原生 Customize name 對話框：實際 user-profile names POST／contacts SetUserTag POST，20 Unicode 字元與清空、唯讀取成功後才可儲存；Moderated／未知狀態不冒充成功，連線失敗保留可重試草稿，Cancel／Escape 不寫入，儲存中禁止重複提交／重新整理／關閉。
- [ ] 以已授權帳號驗證私人暱稱的讀取、儲存／清空、過濾、權限與更新後 primaryName 政策；控制項測試不算登入後端到端。
- [ ] Username 原版 hybrid Close／Success 自動完成事件、Android 入口與已授權帳號的實際儲存／權限／Cookie 輪替；不追加 WebView 操作或實機測試，依使用者要求交由其裝置驗證。
- [ ] 以已授權帳號驗證 biography／Display Name 真實儲存、過濾／PIN／冷卻／節流拒絕及原生畫面；username、ProfilePlatform bio 分支與編輯器其餘政策仍未完成。
- [ ] 以已授權測試帳號及對象驗證上述真實寫入、服務拒絕、資料刷新與帳號切換。測試 session／回應生命週期測試不是登入後端到端證據。
- [ ] Follow／Unfollow 的實際使用者 IXP 條件與操作、Report 原版流程、其他平台／實驗變體。
- [x] 桌面 Profile Report 接上原版 legacy `GenericWebPage` 對應網址，以獨立 private WebView 承接目前登入 session；站內 Back／Escape 保留 Profile／捲動，帳號切換／登出／離開頁面釋放檢舉頁，載入失敗可重試且不開外部瀏覽器。
- [ ] Android Report／revamp overlay 與平台實驗分支；WebView 實機操作依使用者要求留待其裝置驗證，不再追加自動化 WebView 測試。
- [ ] 納入實際 CurrentlyWearing／Experiences／ProfileBackground 等資料；缺席元件與隱私限制不改成假內容或「空資料成功」。
- [x] 依實際 `componentOrdering` 顯示已支援的 header／About／CurrentlyWearing／Experiences；缺席元件不產生標題、空資料訊息或空白區塊。
- [x] 以原版 catalog items/details 讀取 Asset／Bundle 商品資料，套用原版售價／下架／ID 排序與真實縮圖；匿名 POST 使用實測必要的一次 CSRF 換票，保留驗證挑戰與 HTTPS 邊界。
- [x] 精選 Experiences 保留服務 universe 順序，連至站內遊戲詳情；View All 進入既有公開作品分頁，返回主內容時保留人物、分頁與捲動身分。
- [x] 接入原版 Inventory／FavoriteExperiences 主內容：實際請求、順序／存在條件、共用 metadata／圖片快取、個別商品／作品導覽、空列隱藏及 metadata revision；收藏作品已有已授權 Linux 四張卡／詳情／媒體／Servers／返回／窄版橫捲實證。
- [ ] 取得非空 Inventory 的服務／原生端到端，以及新收藏／Inventory 區塊的 Windows／裝置、完整政策與原版佈局驗證。
- [x] Creations 的 Refresh 留在目前人物／作品分頁並保留捲動身分；只在第一頁成功後替換舊作品，失敗保留成功內容，generation 拒絕舊分頁，載入中禁止重複刷新；尚未請求時不宣稱沒有公開作品，缺少 Header／Users 名稱也不使作品 loader panic。
- [x] 主 Profile／About 詳情重新整理保留同一人物、session、成功元件／圖片／收藏快取與捲動身分；舊 generation 丟棄，兩分割皆成功才移除已缺席元件，補充失敗可局部重試，不把暫時失敗當空資料。公開 identity／portrait 可重取，舊回應不覆蓋已接受名稱；三種社交列表第一頁成功才替換，分頁追加去重，失敗保留列表／頭像，重新整理不重設列表捲動身分。訪客列表只刷新可見 metadata，仍保留登入入口。
- [x] 遊戲使用者開發者依原版 deferred22 #4371 進站內 Profile；巢狀人物／同一遊戲重訪／唯讀 Avatar 能逐層返回，保留實際頁面物件、遊戲分頁／媒體／伺服器／捲動身分與既有 Profile 歷史；快取頁同步帳號／已接受名稱並拒絕登出前的舊回應，不替換自己的 Avatar editor。群組／平台政策、登入後操作及原版像素一致性仍未完成。
- [x] 目前穿戴商品連至站內 Asset／Bundle 詳情，顯示實際描述、創作者、售價狀態和收藏數；已載入資料重用，重新整理失敗不清空成功內容。
- [x] Bundle 內含商品可逐層進入；創作者 Profile、同人物連結與 Back／Escape 保留原商品／父 Bundle／主 Profile 的導覽及捲動身分，帳號切換清除舊資料。
- [x] Asset／Bundle 收藏狀態使用目前帳號的原版 catalog GET，Favorite POST `{}`／Unfavorite bodyless DELETE 共用既有 HTTPS／CSRF／challenge 邊界；未知／載入中不寫入，訪客導向登入，失敗保留狀態，只有 accepted write 調整已知收藏數，巢狀歷史與帳號隔離有控制項／HTTP transport 回歸。
- [ ] 以已授權帳號驗證收藏狀態讀取、增加／移除與實際權限；匿名 Asset favorite GET 實測401，不能算未收藏或成功讀取。
- [ ] 完成 Bundle 詳情 loader 的成功服務／原生端到端驗證，以及 whole-avatar inspect、試穿、購買、收藏操作與原版政策；Bundle192 獨立 metadata／420px 圖片 live contract 現已通過；較早 HTTP429 失敗保留為歷史證據，完整原生 Bundle 導覽／操作仍未驗證。
- [x] About 僅在服務實際提供元件時顯示其 description／joinDateTime，不再以獨立 Users biography 填補缺席元件。
- [x] 對照原版兩行 biography 預覽、More → 站內 About 詳情頁；Back／Escape 先回主內容並還原捲動。詳情依序顯示 description、社交目標、名稱歷史與可用加入年份，實際控制項覆蓋缺席／空資料及帳號切換；社交目標沿用原版空 callback 的唯讀語意，不假造外部連結操作。
- [x] 接上原版 essential／supplementary 兩階段請求並合併已提供元件；補充請求失敗不清掉成功 header／穿戴，具備獨立載入、錯誤與 Retry details，過期回應同樣丟棄。
- [ ] 以已授權帳號驗證非空 About、社交目標與名稱歷史的服務資料／原生畫面；品牌圖示、rich text、正確本地化和 active sheet／new-header 變體仍待補全。
- [ ] 非空 ProfileBackground 的原版 wrapper、About 剩餘政策／呈現變體、商品 inspect／buy 條件與操作。
- [x] 把整份 ProfilePlatform 回應當成檢視者相關資料處理，切換帳號時清除並丟棄舊回應，同時保留人物導覽與自己的 Avatar 草稿隔離。
- [x] 已接入的 header 採帳號 generation，切換 session 立即清除名字／計數／錯誤／請求狀態；歷史 Profile 同樣清除。公開 Users 請求失敗不再遮掉已成功載入的 ProfilePlatform header 與 Avatar／作品導覽。

原版 #21 proto #46222／#46223 定義只讀 POST 與 request body，#46226／#46349 定義 User header／actions／about 的 component 請求，#35121 定義元件、動作與 social-count enabled keys。實際匿名 user 1 請求已回 HTTP 200：header 含真實三種數量、viewerRelationship，且三種計數的 enabled flag 都為 false；完整 component 請求回傳 ProfileBackground → UserProfileHeader → Actions → CurrentlyWearing → Experiences 的排序，且未回傳所要求的 About／FavoriteExperiences／Inventory 等元件。這是該次匿名服務回應，不是所有帳號、實驗或原版整頁版面的通用證明；目前已接入 header、實際排序、CurrentlyWearing、Experiences 與條件式 About；Actions 與 About 已按下列增量部分接入；非空背景與其他未支援元件仍未完成。

Header 增量的原版／備用字型測試各 70 項通過、11 項有意略過；實際匿名 ProfilePlatform header contract 通過，19 項來源解析測試通過。Linux all-target／Windows／Android Clippy 已通過；真實原生 Linux 1440×1000／700×600 畫面已檢查，三個 false 計數按鈕點按後維持原頁，正常關閉退出 0。新增控制項測試覆蓋 true／false／缺席 flag、未取得 header、舊帳號成功／失敗回應、Users HTTP 429 與作品回應晚於帳號切換。Windows／Android [46236413621](https://github.com/BunProject/rsblox/actions/runs/46236413621) 已通過：18 張 PNG、六個字型與兩個安裝包獨立核對；兩種字型的 Profile／Followers 共四張畫面已檢查，顯示真實 header 與停用計數。完整記錄見 `ui-reference/rsblox-windows-captures.json` 的 `profilePlatformHeaderVerification`；這仍不是登入後或 Windows 點按驗證。

有序內容增量的原版／備用字型測試各 73 項通過、12 項有意略過；3 項實際公開 Profile contract 通過，包括原版 ProfilePlatform、Asset／Bundle catalog POST、精選遊戲順序和真實 CDN 圖片。19 項來源解析測試通過。原生 Linux 實際操作已檢查精選作品／全部作品 → 詳情 → 返回、公開 Avatar → 返回、穿戴橫向捲動與窄版縱向捲動；正常關閉退出 0。捲動曾觸發逐張縮圖請求的 429，已改為合併穿戴縮圖、單一在途批次與最多八個同時 CDN 下載；修正後重跑不再出現該錯誤。這些仍不代表登入後操作或 Windows 互動驗證；Windows／Android [46240779132](https://github.com/BunProject/rsblox/actions/runs/46240779132) 已通過，22 張 Windows PNG、六個原版字型及兩個安裝包已獨立核對；兩種字型的 Profile 寬／窄／light 與 Followers 共八張畫面已檢查。備用字型寬版成功顯示真實穿戴商品和作品；其餘五張主內容畫面如實呈現 catalog HTTP 429 與 Retry items，header 和作品仍可用，不能把這五張當成穿戴載入成功。完整證據記於 `profilePlatformContentVerification`，兩個安裝包均不含專有字型。

Actions 增量目前的原版／備用字型測試各 78 項通過、12 項有意略過；3 項實際公開 Profile contract、19 項原版來源解析測試，以及 Linux all-target／Windows／Android Clippy 通過。原生 Linux 1440×1000／700×600 實際點按確認 Connect／Block 在訪客狀態開啟登入視窗，選單的 Report 停用，Escape 關閉選單後仍在 Profile；七張畫面已檢查，正常關閉退出 0。更多操作原先使用的文字省略號在原版字型缺字，已改用既有 Builder／Tabler 圖示並重跑驗證。Block 確認／取消、自己的 Avatar 入口與舊帳號寫入回應由真實控制項／狀態回歸覆蓋，尚未以已授權帳號向服務執行寫入；Windows／Android [46271749184](https://github.com/BunProject/rsblox/actions/runs/46271749184) 已通過；22 張 Windows PNG、六個字型與兩個不含專有字型的安裝包獨立核對，八張 Profile／Followers 圖片已檢查。兩種字型的 dark 寬版成功載入真實穿戴，其餘四張主內容圖如實顯示 catalog HTTP 429 與 Retry items，兩張 Followers 為登入狀態。這仍不是 Windows 點按或登入後寫入驗證，完整記錄為 profileActionsVerification。

About 增量的原版／備用字型測試各 81 項通過、12 項有意略過，三項實際公開 contract 與跨平台 Clippy／原生 build 通過。實測發現 onlyEssentialComponents=false 不是完整回應，單獨取代初始請求會丟失 header；已改為原版兩階段合併，且真實公開 contract 直接測非同步 loader。原生寬／窄版 Profile／登入入口已重跑並正常退出0；匿名 users1／156 未提供 About，沒有向產品畫面注入資料，故這些圖片不算 About 詳情端到端驗證。當前採 #491 的 legacy 詳情頁基線，不宣稱已確認使用者的實際 sheet 實驗；Windows／Android [46274819191](https://github.com/BunProject/rsblox/actions/runs/46274819191) 已成功，對應 dbef405；22 張 PNG、六個字型、兩個無專有字型的安裝包及七張 Linux 圖片已獨立核對。八張 Profile／Followers Windows 圖片已檢查：備用字型 dark 寬版載入真實穿戴，其餘五張主內容圖為 catalog HTTP 429／Retry items，兩張 Followers 為登入入口；皆未提供非空 About。完整記錄為 profileAboutVerification，並不代表 Windows 點按或 About 服務詳情已驗證。

補充重試現在只重取 supplementary partition，不清除已成功的 header／數量、服務排序與穿戴，也不重送 essential 請求。三項真實公開 contract 已重跑，其中內容 contract 檢查實際重試前後保留上述資料；原版／備用字型仍各81項通過、12項有意略過，跨平台 Clippy 通過。Windows／Android [46276904282](https://github.com/BunProject/rsblox/actions/runs/46276904282) 已成功，對應411d3fd；22張 Windows PNG 尺寸／雜湊／退出狀態、六個字型與兩個無專有字型的安裝包已獨立核對，dist 已更新至此版本，尚不含其後的 biography 編輯。八張 Profile／Followers 圖片已檢查：兩種字型 dark 寬版載入真實穿戴，其餘四張主內容圖為 catalog HTTP429／Retry items，兩張 Followers 為登入入口。完整記錄為 profileSupplementRetryVerification；啟動畫面不證明 Retry details 的指標操作或登入後驗證。

Display Name 增量的原版／備用字型各86項通過、12項有意略過；Linux／Windows／Android Clippy、原生 build 與19項來源解析通過。真實控制項覆蓋480／700／1440 dark／light、Unicode計數、Clear／輸入／取消、過期驗證、失敗輸入及 accepted result 後的共用名稱更新，不替換session或帳號ID。已重跑的3項公開 live contract 均因連線逾時失敗，不能算通過；原生Linux仍取得ProfilePlatform／穿戴／作品而保留Users請求錯誤，五張畫面確認錯誤／登入／Escape／返回Home，退出0，並不是登入後編輯器證據。先前biography版72d7b46的Windows／Android CI46279852834已通過，22張PNG、六個字型、兩個無專有字型包已核對；八張Profile／Followers圖為1張成功穿戴、5張429／Retry items、2張登入。dist更新至72d7b46，不含Display Name後續實作。原版照片入口#47005的相機／表情分支、username嵌入頁、實際登入寫入與平台政策仍未完成。

Report 增量當時的 `dist/` 對應原始碼版40a7a73，包含先前的 biography／Display Name；[Windows／Android CI46344641855](https://github.com/BunProject/rsblox/actions/runs/46344641855) 兩個建置均已成功。兩個下載包與本地二進位的SHA-256已核對，Windows新授權檔以CRLF正規化後與來源一致，包內沒有獨立TTF／OTF檔；記錄為`profileReportBuildVerification`。依使用者要求不再追加WebView操作／實機測試，由使用者稍後在自己的裝置驗證。本輪未獨立檢查CI畫面，不以建置成功冒充檢舉送出或Windows輸入驗證；Android Report仍停用。

穿戴商品詳情增量的原版／備用字型各95項通過、14項有意略過；控制項覆蓋480／700／1440 dark／light、Tab／Enter、巢狀返回、同人物創作者、快取重用、重新整理失敗及帳號／舊回應隔離。獨立 Asset contract 已取得實際 metadata 與420×420 CDN 圖片；Bundle contract 回HTTP429失敗。原生Linux已檢查訪客 Profile → cap詳情 → 創作者 → Escape回商品 →700px窄版 → Escape回主頁；首次驅動關閉逾時，修正X11同步後的另一次執行正常退出0，但該次主頁是429狀態。這些不是購買、完整Bundle端到端或Windows輸入證據；Profile及整體目標仍進行中，未追加WebView功能／實機測試。

穿戴商品版77f86c0的 [Windows／Android CI46351293957](https://github.com/BunProject/rsblox/actions/runs/46351293957) 已成功；22張Windows PNG尺寸／雜湊／退出狀態、六個字型雜湊與兩個安裝包獨立核對，當時的`dist/`及其checksum對應此原始碼版本。已檢查的八張Profile／Followers圖為兩張成功穿戴主頁、四張catalog429主頁、兩張登入入口；皆不是Windows點按或商品詳情E2E。記錄為`profileWornItemVerification`，保留Asset live通過／Bundle live失敗與WebView裝置驗證交接的限制。

收藏增量依原版 #4759／#4763／#4766／#4771／#4775 接上同帳號 Asset／Bundle GET、POST及DELETE。原版／備用字型各100項通過、14項有意略過，三平台Clippy、Linux build及19項來源解析通過；真實loopback HTTP覆蓋DELETE空body、CSRF輪替、拒絕回應與遮蔽，不是Roblox登入寫入證據。原生Linux訪客從真實cap詳情按Favorite開啟登入、Escape關閉、700px版面與Escape返回主頁已檢查，正常退出0；PageDown沒有捲動窄版，因此不宣稱該圖證明鍵盤存取折線下控制項。收藏登入後服務驗證及Profile其餘主要內容仍未完成；收藏版 f6b9c2d 的 Windows／Android CI46355533523 已成功，22張PNG、六個字型雜湊、兩個安裝包、授權檔及無獨立字型的檢查均通過；`dist/`與checksum已更新。八張檢查圖為一張成功穿戴主頁、五張catalog429主頁、兩張登入入口，記錄為`profileItemFavoriteVerification`，不是收藏點按或登入寫入證據。

Username 入口版70b4e0a 的 CI46359750581 已成功；22張PNG尺寸／解碼／雜湊／退出碼、六字型、授權檔與無獨立字型、兩個安裝包均核對，`dist/`及checksum已更新至70b4e0a。八張檢查圖為一張成功穿戴主頁、五張catalog429主頁、兩張登入入口；`profileUsernameEntryBuildVerification`不代表Username或private browser操作、實際價格／寫入／Cookie輪替成功。後續名稱歷史同步修正尚不在這兩包內。

巢狀返回版的安裝包已核對至 c9ea075／[CI46412254575](https://github.com/BunProject/rsblox/actions/runs/46412254575)，包含其後的名稱歷史同步、私人暱稱、Creations Refresh 與巢狀返回修正；前述各增量的安裝包敘述為當時狀態。22張PNG解碼／尺寸／雜湊／退出碼、六字型與來源manifest、兩包checksum／授權／無獨立字型、Windows x64 PE、APK arm64 ELF 16KB／ZIP對齊／簽章及SDK28／target35／landscape均已獨立檢查。八張Profile／Followers圖為一張成功穿戴、五張catalog429、兩張登入入口，不能視為Windows互動或登入後操作；完整範圍記在`profileNavigationBuildVerification`。Profile及整體四頁目標仍未完成，沒有追加WebView操作／實機測試。

名稱歷史回歸先重現父Profile仍顯示舊名，再驗證同一session的名稱快照同步、不重設導覽／計數、舊Header防倒退與明確刷新採用新服務值。原版／備用字型各103項通過、14項有意略過，三平台lint、Linux build、19項來源解析通過；沒有追加WebView操作／裝置測試，整體目標仍未完成。

Creations 刷新修正的原版／備用字型各107項通過、15項有意略過；另行執行的真實公開作品 loader／egui Refresh contract 通過。三平台lint、Linux build、19項來源解析通過。原生Linux訪客實際 View All →1440px刷新→700px刷新→滑鼠滾輪→Escape回主內容已檢查六張圖，正常退出0；不代表登入後、Windows輸入或整體Profile完成。私人暱稱版940bcf9的CI46365421442與名稱歷史版a0b8f3a的CI46361775806已成功，但尚未獨立稽核其產物；已稽核的dist仍是70b4e0a。
主 Profile 刷新修正的原版／備用字型各115項通過、15項有意略過；Linux／Windows all-target 與 Android arm64 library Clippy、Linux build、19項來源解析通過。另行執行的真實公開 ProfilePlatform／catalog／CDN 契約及 Bundle192 metadata／420px 圖片 loader 通過；先前429仍為歷史失敗，並非全面連線恢復。最終原生 Linux 六張畫面確認1440px／700px刷新、載入中標頭不跳動、原穿戴卡及圖片在後續catalog429仍保留、窄版真實滾輪捲動，正常退出0。另四張700px畫面確認實際拖動捲軸令名字上移20px後，按部分可見的Refresh，名字／驗證／username／計數區域在載入前中後逐像素相同；第一次同幀拖動沒有捲動，不計證據。這不證明任意位置、登入後社交列表寫入、Windows輸入或Android裝置。最新可交付dist已更新並核對至aee4d62／[CI46426917543](https://github.com/BunProject/rsblox/actions/runs/46426917543)：22張PNG、六字型、兩包checksum／授權／README／無專有字型、PE x64、APK arm64 ELF16KB／ZIP對齊／v2簽章／SDK28／target35／sensorLandscape皆通過；八張Profile／Followers為一張成功穿戴、五張429、兩張登入入口，不是Windows互動證據。完整範圍記在`profileRefreshBuildVerification`。Profile及四頁整體仍未完成，沒有追加WebView操作／裝置測試。

### 接續補全

- [ ] 連接請求、接受／忽略／移除、追蹤、封鎖及檢舉，逐項遵循原版條件與操作確認。
- [ ] 徽章、收藏、目前穿戴等主要原版內容區塊。
- [ ] 自己／他人、隱私限制、帳號不可用及原版 Profile 平台／SDUI 變體。

## 遊戲縮圖詳情頁：Profile 主要功能完成後執行

- [ ] 補齊主要資訊、媒體，以及 About／Store／Servers 的真實資料與操作。
- [ ] 串接創作者 Profile、收藏、商品和伺服器入口。
- [ ] 完整保留進入來源、分頁、捲動及返回狀態。
- [ ] Play／Join 等尚未串接的能力不偽裝成可用，不模擬成功。

## Connections：接續遊戲詳情頁

- [ ] 補齊列表、邀請、找人、線上／遊戲中狀態及 Profile 導覽。
- [ ] 完整驗證請求、接受、忽略與移除流程。
- [ ] 補齊分頁、重新整理、空列表、失敗與帳號隔離。

## Avatar：接續 Connections

- [ ] 補齊主要分類、目前穿戴、身體設定與 Characters。
- [ ] 完整檢查套用、儲存、放棄變更與未儲存狀態。
- [ ] 檢查 2D／3D 預覽、重新載入，以及公開唯讀預覽與自己的草稿隔離。

## 各階段驗收

- 功能：入口、主要操作與返回路徑可用；不靠外部網頁代替原版應有的站內介面。
- 資料：使用實際 Roblox API 和既有信任邊界；正確呈現隱私、載入、空資料與錯誤，不補假資料。
- 畫面：檢查 Windows 實際渲染、寬／窄版、鍵盤、焦點及必要互動狀態。
- 回歸：執行相關真實控制項測試、原版／備用字型測試及跨平台建置檢查。
- 證據：分開記錄來源對照、啟動畫面、實際互動及登入後驗證，缺少的證據不視為通過。

## 不變條件

保留 upstream 原始碼、帳號與憑證隔離、安全診斷與 Export log；不加入假成功或產品介面中的開發範圍聲明；Android 維持橫向。不在主要頁面完成前重回零碎偏好設定或無關重構。
