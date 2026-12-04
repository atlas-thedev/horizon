#!/usr/bin/env python3
"""Fast (<1s) post-patch Rust signature and call-site arity checker.

Usage: verify_patches.py <patched-horizon-src>

Runs right after `Apply Native patches and branding` in CI (and in unit tests)
to catch signature/arity mismatches like preview3d::draw_wheel before a 20-minute
cargo build starts.
"""
import pathlib
import re
import sys


def count_top_level_args(text: str, open_paren_idx: int) -> int:
    depth = 0
    in_str = False
    escape = False
    seg_has_token = False
    count = 0
    i = open_paren_idx
    n = len(text)
    while i < n:
        ch = text[i]
        if in_str:
            if escape:
                escape = False
            elif ch == "\\":
                escape = True
            elif ch == '"':
                in_str = False
            i += 1
            continue
        if ch == '"':
            in_str = True
            seg_has_token = True
            i += 1
            continue
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            nl = text.find("\n", i)
            i = n if nl < 0 else nl + 1
            continue
        if ch in "([{":
            depth += 1
            if depth > 1:
                seg_has_token = True
        elif ch in ")]}":
            depth -= 1
            if depth == 0:
                if seg_has_token:
                    count += 1
                return count
        elif ch == "," and depth == 1:
            if seg_has_token:
                count += 1
                seg_has_token = False
        elif depth == 1 and not ch.isspace():
            seg_has_token = True
        i += 1
    raise SystemExit("verify_patches: unclosed parenthesis while scanning Rust call site")


def check_call_arity(tree: pathlib.Path, qualified_fn: str, expected_args: int) -> list[str]:
    pattern = re.compile(rf"\b{re.escape(qualified_fn)}\s*\(")
    failures: list[str] = []
    for rs in sorted(tree.rglob("*.rs")):
        src = rs.read_text(encoding="utf-8")
        for m in pattern.finditer(src):
            line_start = src.rfind("\n", 0, m.start()) + 1
            prefix = src[line_start : m.start()].lstrip()
            if prefix.startswith("//") or "fn " in prefix:
                continue
            got = count_top_level_args(src, m.end() - 1)
            if got != expected_args:
                line_no = src.count("\n", 0, m.start()) + 1
                failures.append(f"{rs.relative_to(tree)}:{line_no}: {qualified_fn} got {got} args, expected {expected_args}")
    return failures


def verify_tree(src_root: pathlib.Path) -> list[str]:
    errors: list[str] = []
    native_dir = src_root / "crates/horizon-client/src/game/native"
    if not native_dir.is_dir():
        return [f"Missing patched native dir: {native_dir}"]

    preview3d_path = native_dir / "native_client/preview3d.rs"
    if not preview3d_path.is_file():
        return [f"Missing {preview3d_path}"]
    preview3d = preview3d_path.read_text(encoding="utf-8")
    m = re.search(r"pub fn draw_wheel\s*\(", preview3d)
    if not m:
        errors.append("preview3d::draw_wheel declaration not found")
    else:
        expected = count_top_level_args(preview3d, m.end() - 1)
        if expected != 6:
            errors.append(f"preview3d::draw_wheel has {expected} params, expected 6 after native_emotes.py")
        errors.extend(check_call_arity(native_dir, "preview3d::draw_wheel", expected))

    errors.extend(check_call_arity(native_dir, "native_set_world_info", 4))
    errors.extend(check_call_arity(native_dir, "voice::set_local_ign", 1))
    return errors


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("Usage: verify_patches.py <patched-horizon-src>")
    errs = verify_tree(pathlib.Path(sys.argv[1]).resolve())
    if errs:
        for e in errs:
            print(f"ERROR: {e}", file=sys.stderr)
        raise SystemExit(1)
    print("verify_patches: all patched signatures and call sites match")
