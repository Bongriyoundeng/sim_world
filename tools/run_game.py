"""게임을 한 번에 실행한다: 코어 애드온 빌드 → (처음이면) Godot 리소스 가져오기 → 게임 창.

    python tools/run_game.py                 # 평택시 전체 맵으로 게임 창 열기 (평택역 원도심에서 시작)
    python tools/run_game.py --selftest      # 화면 없이 셀프테스트만 (SELFTEST_OK가 나오면 정상)
    python tools/run_game.py --skip-build    # 애드온 빌드를 건너뜀 (이미 빌드했을 때)
    python tools/run_game.py -- --view street --time 21:30   # 뒤에 붙인 인자는 Godot에 그대로 넘김

Godot 4.3 이상과 Rust(cargo)가 필요하다. Godot는 GODOT 환경변수, PATH의 godot·godot4,
Windows WinGet 설치 폴더 순서로 찾는다.
"""

from __future__ import annotations

import argparse
import glob
import os
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CLIENT = ROOT / "client"


def find_godot(console: bool) -> str | None:
    """Godot 실행 파일. console=True면 Windows에서 로그가 보이는 _console 판을 고른다."""
    env = os.environ.get("GODOT")
    if env and Path(env).exists():
        return env
    for name in ("godot", "godot4", "Godot"):
        found = shutil.which(name)
        if found:
            return found
    if sys.platform == "win32":
        base = Path(os.environ.get("LOCALAPPDATA", "")) / "Microsoft" / "WinGet" / "Packages"
        exes = sorted(glob.glob(str(base / "GodotEngine.GodotEngine*" / "Godot_v4*_win64*.exe")))
        exes = [e for e in exes if e.endswith("_console.exe") == console] or exes
        if exes:
            return exes[-1]
    return None


def main() -> int:
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--selftest", action="store_true", help="화면 없이 셀프테스트만 돌리고 결과를 출력")
    p.add_argument("--skip-build", action="store_true", help="애드온 빌드를 건너뜀")
    p.add_argument("godot_args", nargs="*", help="-- 뒤에 붙이면 Godot 사용자 인자로 넘김")
    args = p.parse_args()

    godot = find_godot(console=args.selftest)
    if godot is None:
        print("Godot를 찾지 못했습니다. https://godotengine.org 에서 4.3 이상을 설치하거나 "
              "(Windows: winget install GodotEngine.GodotEngine) GODOT 환경변수에 실행 파일 경로를 넣으세요.")
        return 1

    if not args.skip_build:
        print("1/3 코어 애드온 빌드 (처음에는 몇 분 걸립니다)…", flush=True)
        r = subprocess.run([sys.executable, str(ROOT / "tools" / "build_godot_addon.py")])
        if r.returncode != 0:
            print("애드온 빌드 실패: Rust(cargo)가 설치돼 있는지 확인하세요 (https://rustup.rs).")
            return r.returncode

    if not (CLIENT / ".godot").exists():
        print("2/3 Godot 리소스 가져오기 (처음 한 번)…", flush=True)
        subprocess.run([godot, "--headless", "--path", str(CLIENT), "--import"])

    if args.selftest:
        print("3/3 셀프테스트…", flush=True)
        return subprocess.run([godot, "--headless", "--path", str(CLIENT), "--", "--selftest", *args.godot_args]).returncode

    print("3/3 게임 창을 엽니다. 조작법: client/README.md '플레이' 표 (H 지표 레이어, N 계절 진행)", flush=True)
    return subprocess.run([godot, "--path", str(CLIENT), "--", *args.godot_args]).returncode


if __name__ == "__main__":
    sys.exit(main())
