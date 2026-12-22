"""Check the running Mac workspace with cua-driver and a synthetic scroll window."""
import argparse
import json
from pathlib import Path
import re
import subprocess
import time


def call(method, **params):
    return json.loads(subprocess.check_output(["cua-driver","call",method,json.dumps(params)], timeout=12))


def window(pid, title):
    rows = call("list_windows",pid=pid)
    if isinstance(rows,dict):
        rows=rows["windows"]
    matches=[r["window_id"] for r in rows if r.get("title")==title]
    if len(matches)!=1:
        raise RuntimeError("Expected one " + title)
    return matches[0]


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    modes=parser.add_mutually_exclusive_group()
    modes.add_argument("--resume",action="store_true")
    modes.add_argument("--disconnect",action="store_true")
    modes.add_argument("--receive",action="store_true")
    parser.add_argument("--stress60",action="store_true")
    args=parser.parse_args()
    pid=int(subprocess.check_output(["pgrep","-x","ShareScreenApp"]).strip())
    workspace=window(pid,"ShareScreen 工作區")

    def observe(w):
        return call("get_window_state",pid=pid,window_id=w,include_screenshot=False,max_elements=400)

    def click(label):
        state=observe(workspace)
        for line in state["tree_markdown"].splitlines():
            m=re.search(r'\[(\d+)\] AXButton \('+re.escape(label)+r'[,，)]',line)
            if m and "enabled=false" not in line:
                token=state["snapshot_id"]+":"+m[1]
                call("run_steps",pid=pid,window_id=workspace,steps=[dict(tool="click",args=dict(element_token=token))],observe={"include_screenshot":False})
                return True
        return False

    if args.disconnect or args.receive:
        tree=observe(workspace)["tree_markdown"]
        if "正在操作對方電腦" in tree:
            raise RuntimeError("Return to Mac before switching")
        if "中斷連線" in tree:
            if not click("中斷連線"):
                raise RuntimeError("Cannot disconnect")
            time.sleep(2)
        if args.disconnect:
            return
        tree=observe(workspace)["tree_markdown"]
        if "等待連線" in tree and "停止共享" in tree:
            if not click("停止共享"):
                raise RuntimeError("Cannot end previous wait")
            time.sleep(1)
        if not click("接受控制"):
            raise RuntimeError("Receiver role unavailable")
        time.sleep(1)
        tree=observe(workspace)["tree_markdown"]
        config=Path.home()/"Library/Application Support/ShareScreen/config-v1.json"
        fp=json.loads(config.read_text())["paired_peer"]
        if not re.fullmatch("[a-fA-F0-9]{64}",fp) or "裝置 "+fp[:16] not in tree or "Thunderbolt Bridge" not in tree:
            raise RuntimeError("Expected saved peer and Thunderbolt Bridge")
        if not click("開始共享"):
            raise RuntimeError("Cannot start receiver")
        time.sleep(.6)
        if fp not in observe(workspace)["tree_markdown"]:
            raise RuntimeError("Incorrect peer in confirmation")
        try:
            granted=click("僅允許本次")
        except subprocess.CalledProcessError:
            # Dismissing a SwiftUI sheet may invalidate the click observation.
            time.sleep(.6)
            after=observe(workspace)["tree_markdown"]
            if "等待連線" not in after or "停止共享" not in after:
                raise
            granted=True
        if not granted:
            raise RuntimeError("Cannot verify peer for the single-session grant")
        time.sleep(.8)
        if "等待連線" not in observe(workspace)["tree_markdown"]:
            raise RuntimeError("Receiver not waiting")
        print("PASS Mac receiver waiting for paired Windows")
        return
    if args.resume:
        used=set()
        for _ in range(35):
            tree=observe(workspace)["tree_markdown"]
            if "所選螢幕已顯示延伸桌面" in tree:
                break
            for label in ["繼續延伸桌面","延伸桌面","連線到裝置","重新連線","控制其他電腦"]:
                if label in used:
                    continue
                try:
                    pressed=click(label)
                except (subprocess.CalledProcessError, subprocess.TimeoutExpired):
                    # A keychain sheet can invalidate the snapshot after the
                    # action succeeded. Require a real transition, never replay.
                    time.sleep(1)
                    current=observe(workspace)["tree_markdown"]
                    if not any(t in current for t in ("狀態：已就緒","狀態：控制中","正在連線到裝置")):
                        raise
                    pressed=True
                if pressed:
                    used.add(label)
                    break
            time.sleep(1)
    tree=observe(workspace)["tree_markdown"]
    if "所選螢幕已顯示延伸桌面" not in tree or "狀態：控制中" not in tree:
        raise RuntimeError("Mac extension and input required")
    if "正在操作對方電腦" in tree:
        raise RuntimeError("Return to Mac before measuring presentation")
    if not click("連線詳情"):
        raise RuntimeError("Diagnostics unavailable")
    time.sleep(1)
    status=window(pid,"連線詳情")
    root=Path(__file__).resolve().parents[2]
    exe=root/"target/dual/motion"
    exe.parent.mkdir(parents=True,exist_ok=True)
    subprocess.run(["swiftc",str(root/"scripts/dual/Motion.swift"),"-o",exe],check=True)
    samples=[]
    count=12 if args.stress60 else 3
    with subprocess.Popen([exe,str(5+count*3)]) as proc:
        time.sleep(3)
        for _ in range(count):
            time.sleep(2.5)
            for line in observe(status)["tree_markdown"].splitlines():
                match=re.search(r"提交呈現：([0-9.]+) fps",line)
                if match:
                    samples.append(float(match[1]))
                if any(k in line for k in ("Mac 擷取","完成連線寫入","Windows 收到","1080p，","延伸就緒","近期送出影像")):
                    print(line[:200],flush=True)
        if proc.wait(timeout=15):
            raise RuntimeError("Scroll fixture failed")
    if len(samples)!=count or min(samples)<=0:
        state=observe(workspace)["tree_markdown"]
        reason="decode queue stalled" if "decode queue stalled" in state else "missing presentation sample"
        raise RuntimeError(f"{reason} ({len(samples)}/{count} samples)")
    print("Windows presentation",samples,"mean",round(sum(samples)/len(samples),2),flush=True)
    if args.stress60 and (min(samples)<57 or sum(samples)/len(samples)<59):
        raise RuntimeError("60 fps target missed")
    print("PASS Windows presentation", flush=True)


if __name__=="__main__":
    main()
