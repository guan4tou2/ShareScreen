# ShareScreen 品牌圖示

兩塊螢幕代表兩台電腦，中間的綠線是共同邊界，白色游標跨過邊界，代表一組鍵鼠跨到另一台。顏色取自兩端共用的柔霧青深色色票（`scripts/workspace_ui.py`）。

| 檔案 | 用途 |
| --- | --- |
| `sharescreen-mark.svg` | 圖形本身，透明背景。Windows 圖示由它產生。 |
| `sharescreen-app-mac.svg` | 放在 macOS App 圓角底板上的版本。Mac App 圖示與 README 使用。 |

顏色：左螢幕 `#318391` 到 `#226773`，右螢幕 `#8FD2D9` 到 `#61B1BA`，共同邊界 `#4DC48E`，游標白底 `#FFFFFF` 加 `#131719` 描邊。Mac 底板 `#21272B` 到 `#131719`，邊框 `#39454B`。

修改任一 SVG 後執行 `scripts/make_icons.sh`，會重新產生並覆蓋：

- `crates/sharescreen-windows/native/app.ico`（16 到 256 像素共 9 種尺寸）
- `apps/macos/Resources/AppIcon.icns`

產生的檔案已提交，一般建置不需要 rsvg-convert、ImageMagick 或 iconutil。

Mac 選單列維持 SF Symbols，因為它的圖示會依連線狀態改變。
