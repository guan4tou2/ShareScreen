# ShareScreen 品牌圖示

兩塊藍色區域代表兩台電腦，白色游標跨過中間的縫，代表一組鍵鼠跨到另一台。

| 檔案 | 用途 |
| --- | --- |
| `sharescreen-mark.svg` | 圖形本身，透明背景。Windows 圖示由它產生。 |
| `sharescreen-app-mac.svg` | 放在 macOS App 圓角底板上的版本。Mac App 圖示與 README 使用。 |

顏色：深藍 `#2F6FD6`、淺藍 `#8DB3F5`、游標白底 `#FFFFFF` 加深灰描邊 `#1E2A36`。Mac 底板 `#F6F8FB`。

修改任一 SVG 後執行 `scripts/make_icons.sh`，會重新產生並覆蓋：

- `crates/sharescreen-windows/native/app.ico`（16 到 256 像素共 9 種尺寸）
- `apps/macos/Resources/AppIcon.icns`

產生的檔案已提交，一般建置不需要 rsvg-convert、ImageMagick 或 iconutil。

Mac 選單列維持 SF Symbols，因為它的圖示會依連線狀態改變。
