"""规范修仙时代配角角色 ID，并同步群像成员引用；移除测试角色。"""
from __future__ import annotations

import json
import shutil
from datetime import datetime
from pathlib import Path

DATA = Path(r"E:\GitHub\CYSJ\data")
STAMP = datetime.now().strftime("%Y%m%d-%H%M%S")
BACKUP = Path(r"E:\GitHub\CYSJ\backups") / f"config-id-fix-{STAMP}"

RENAME = {
    "0bc29fab-029e-47b2-a511-4b7421255279": "xiuxian_he",
    "24695b4f-51b0-480b-a149-4f2cf66f44a7": "xiuxian_sun",
    "841f4a1e-4de9-4c6f-90d7-e6f764a3c135": "xiuxian_zhou",
    "d4cec67b-db87-44c4-918e-69ec91c5e9ce": "xiuxian_zhao",
}
REMOVE_CHARACTERS = ["测试角色林晚"]


def backup(path: Path) -> None:
    dest = BACKUP / path.relative_to(DATA)
    dest.parent.mkdir(parents=True, exist_ok=True)
    if not dest.exists():
        shutil.copy2(path, dest)


def replace_ids(value):
    if isinstance(value, str):
        return RENAME.get(value, value)
    if isinstance(value, list):
        return [replace_ids(item) for item in value]
    if isinstance(value, dict):
        return {RENAME.get(k, k): replace_ids(v) for k, v in value.items()}
    return value


def main() -> None:
    changed = {"characters": 0, "actors": 0, "groups": 0, "removed_characters": 0}
    for old_id, new_id in RENAME.items():
        for kind, folder in (("characters", "characters"), ("actors", "actors")):
            src = DATA / folder / f"{old_id}.json"
            if not src.exists():
                continue
            backup(src)
            obj = json.loads(src.read_text(encoding="utf-8"))
            obj["id"] = new_id
            dst = DATA / folder / f"{new_id}.json"
            dst.write_text(json.dumps(obj, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
            src.unlink()
            changed[kind] += 1

    for path in list((DATA / "groups").glob("*.json")):
        raw = path.read_text(encoding="utf-8")
        if not any(old in raw for old in RENAME):
            continue
        backup(path)
        obj = replace_ids(json.loads(raw))
        path.write_text(json.dumps(obj, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        changed["groups"] += 1

    for cid in REMOVE_CHARACTERS:
        for folder in ("characters", "actors"):
            path = DATA / folder / f"{cid}.json"
            if path.exists():
                backup(path)
                path.unlink()
                if folder == "characters":
                    changed["removed_characters"] += 1
    print(json.dumps({"backup": str(BACKUP), **changed}, ensure_ascii=False))


if __name__ == "__main__":
    main()