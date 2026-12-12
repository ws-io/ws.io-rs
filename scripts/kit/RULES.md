# scripts 規範

適用於導入 kit 的 repo 的 `scripts/`；頂層的簡單腳本（docker entrypoint、`modify-files-permissions.sh` 等）不強制。lint 會報的規則不在此列。

## 語言與平台

- 有邏輯的腳本用 TypeScript，以 `scripts/kit/run.sh scripts/<name>.ts` 執行。
- Bash 只用於 Bun 可用前的前置作業、放到系統位置的檔案、薄的指令串接；出現分支、迴圈、解析或錯誤處理就改用 TS。部署到 Windows 目標機、執行時沒有 Bun 的腳本用 PowerShell 5.1。
- 支援 Windows 10 19045+ x64（在 Git Bash 或 MSYS2 中執行）、Ubuntu 24.04+、Debian 12+（PVE 8+）、macOS，不支援其他系統；macOS 的 Bash 腳本需 Homebrew Bash（≥ 4.4）。

## Bash

需要腳本所在目錄時：

```bash
SCRIPT_DIR="$(cd -P -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
cd "${SCRIPT_DIR}"
```

接收使用者路徑參數的腳本不 `cd`，以 `"${SCRIPT_DIR}/..."` 組路徑。

## TypeScript

- 入口檔在 `scripts/` 下、頂層直接執行；被匯入的放 `scripts/libs/`，常數放 `scripts/constants/`。
- kit 已提供的（`@kikiutils/scripts-kit/*`，見 `kit/package.json` 的 `exports`）不另寫。
- 多檔共用的路徑放 `scripts/constants/paths/`：`index.ts` 直接匯出各路徑常數，群組各放一檔，以 `export * as <群組> from './<群組>'` 匯出；`import * as paths` 後以 `paths.<名稱>`、`paths.<群組>.<名稱>` 取用。
- 可重跑：重複執行結果不變；破壞性操作前先確認狀態，需要使用者確認時以 `assertInteractive` 先擋下無終端又沒傳 `--yes` 的執行。
- 錯誤訊息寫原因與下一步。

### 入口檔

- 頂層順序：imports → type → 常數 → CLI 定義 → function → 參數驗證 → 權限檢查 → 前置檢查 → 主流程 → `logger.success`。
- 子命令的選項以參數傳入 function。

## 安全

- secret 不放命令列參數、不輸出到 log。
- 下載後驗 SHA-256（`downloadVerified`）：固定版本寫死 hash；最新版先解析出具體版本，再驗上游提供的 checksum（GitHub release 用 `downloadGithubReleaseAsset`）。
- 系統檔以 `Path` 的 `replaceFile(data, mode)` 寫入，目錄以 `makeDirectory(mode)` 建立；新建的明確指定權限，修改既有檔時省略 `mode` 以保留原權限（`updateTextFile`）；一般檔的內容與權限（與指定的擁有者）都相同時 `replaceFile` 不寫，保留 mtime。
- 需要 root 時以 `assertRoot` 先報錯，不等到寫入系統檔時才失敗。
