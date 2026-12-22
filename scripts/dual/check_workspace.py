"""Exercise the installed Mac workspace without changing connection preferences."""
import re
import subprocess
import time

from mac_workspace import call, window


def main():
    pid = int(subprocess.check_output(["pgrep", "-x", "ShareScreenApp"]))
    wid = window(pid, "ShareScreen 工作區")

    def snapshot():
        return call("get_window_state", pid=pid, window_id=wid, include_screenshot=False, max_elements=450)

    def visit(title, expected):
        state = snapshot()
        index = re.search(r"\[(\d+)\] AXButton \(" + re.escape(title) + r"[,，)]", state["tree_markdown"])
        if not index:
            raise RuntimeError("Missing button " + title)
        token = state["snapshot_id"] + ":" + index[1]
        call("run_steps", pid=pid, window_id=wid, steps=[dict(tool="click", args=dict(element_token=token))],
             observe={"include_screenshot": False})
        for _ in range(12):
            tree = snapshot()["tree_markdown"]
            if all(key in tree for key in expected):
                print("PASS", title, flush=True)
                return
            time.sleep(.15)
        raise RuntimeError(f"Missing content after {title}: {[x for x in expected if x not in tree]}")

    try:
        visit("設定", ["一般", "鍵鼠", "顯示", "檔案"])
        visit("一般", ["外觀", "跟隨系統"])
        visit("鍵鼠", ["游標移動", "捲動", "恢復建議速度"])
        visit("顯示", ["畫面與延伸桌面"])
        visit("檔案", ["共用剪貼簿與檔案"])
        visit("診斷", ["總覽", "網路與連接埠", "除錯"])
        visit("總覽", ["往返延遲", "送出畫面", "接收畫面", "提交呈現"])
        visit("查看除錯資料", ["複製診斷摘要", "重新整理"])
        visit("重新整理", ["診斷摘要"])
        visit("網路與連接埠", ["重新偵測本機介面"])
        visit("重新偵測本機介面", ["網路與連接埠"])
        visit("除錯", ["複製診斷摘要"])
    finally:
        visit("首頁", ["螢幕", "裝置", "設定", "診斷"])


if __name__ == "__main__":
    main()
