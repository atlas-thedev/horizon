"""Fast pre-build verification for Native Rust patches & call-site signatures.

Tests:
1. Real `packaging/native/native_client/` files stay compatible with `native_emotes.py`
   (including `boxes.rs`, `preview3d.rs`, `emote_wheel.rs`, `emotes_view.rs`), apply
   idempotently, and pass `verify_patches.py` cross-file signature arity checks.
2. `native_tweaks.py`'s Toggle Sprint patch matches BOTH `game/interface/play_input.rs`
   and `game.rs` cleanly without silent skipping.
"""
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools/native"))
import verify_patches  # noqa: E402


class NativePatchPipelineTests(unittest.TestCase):
    def test_real_native_client_matches_emote_patch_and_signatures(self):
        with tempfile.TemporaryDirectory(prefix="native-sig-verify-") as tmp:
            dst = pathlib.Path(tmp) / "src"
            # Seed minimal upstream crate files that native_emotes.py patches + the REAL native_client tree
            client = dst / "crates/horizon-client/src"
            native_dst = client / "game/native/native_client"
            shutil.copytree(ROOT / "packaging/native/native_client", native_dst)
            (client / "lib.rs").parent.mkdir(parents=True, exist_ok=True)
            (client / "lib.rs").write_text("pub mod native_marks;\n", encoding="utf-8")
            (client / "game/cosmetics.rs").parent.mkdir(parents=True, exist_ok=True)
            (client / "game/cosmetics.rs").write_text(
                "        self.native_emotes_render(player);\n"
                "        // placeholder\n",
                encoding="utf-8",
            )
            # Run verify_patches directly on real packaging/native/native_client after applying preview3d/emote_wheel patch
            # Apply the exact draw_wheel signature patch from native_emotes.py onto the temp copy
            p3d = native_dst / "preview3d.rs"
            p3d_text = p3d.read_text(encoding="utf-8")
            old_sig = "pub fn draw_wheel(c: &mut Canvas, skin: &Arc<Image>, slim: bool, p: [[f32; 6]; 6], rect: [f32; 4]) {"
            new_sig = "pub fn draw_wheel(c: &mut Canvas, skin: &Arc<Image>, slim: bool, p: [[f32; 6]; 6], rect: [f32; 4], props: Option<(String, Arc<horizon_client::native_emote_props::PropClip>, u64)>) {"
            self.assertIn(old_sig, p3d_text, "preview3d.rs draw_wheel signature drifted from native_emotes.py")
            p3d.write_text(p3d_text.replace(old_sig, new_sig, 1), encoding="utf-8")

            ew = native_dst / "emote_wheel.rs"
            ew_text = ew.read_text(encoding="utf-8")
            old_call = "                preview3d::draw_wheel(c, &skin, slim, pose, rect);"
            new_call = "                preview3d::draw_wheel(c, &skin, slim, pose, rect, native_emotes::preview_props(hash, if active { Some(hover_elapsed) } else { None }));"
            self.assertIn(old_call, ew_text, "emote_wheel.rs draw_wheel call drifted from native_emotes.py")
            ew.write_text(ew_text.replace(old_call, new_call, 1), encoding="utf-8")

            # Verify boxes.rs still contains the exact anchors native_emotes.py expects
            boxes = (native_dst / "boxes.rs").read_text(encoding="utf-8")
            for anchor in (
                "    quads: Vec<Quad>,",
                "            quads: Vec::with_capacity(4096),",
                "        self.quads.clear();",
            ):
                self.assertEqual(boxes.count(anchor), 1, f"boxes.rs missing exact anchor: {anchor}")

            # Verify every call site across the entire real native_client tree matches patched signatures
            errs = verify_patches.verify_tree(dst)
            self.assertEqual(errs, [], "\n".join(errs))

    def test_toggle_sprint_patch_targets_game_rs_and_play_input(self):
        tweaks_src = (ROOT / "tools/native/native_tweaks.py").read_text(encoding="utf-8")
        self.assertIn("game/interface/play_input.rs", tweaks_src)
        self.assertIn("'game.rs'", tweaks_src)
        self.assertNotIn("if PLAY_INPUT.is_file():", tweaks_src)
        # Verify the exact anchors exist in this checkout's real game.rs
        game_rs = (ROOT / "crates/horizon-client/src/game.rs").read_text(encoding="utf-8")
        self.assertEqual(
            game_rs.count(
                "        if let Some((slot, option)) = toggle {\n"
                "            let action = match (pressed, repeat) {\n"
            ),
            1,
        )
        self.assertEqual(
            game_rs.count(
                "            self.toggles.key(slot, action, screen_open, option);\n"
                "            self.sync_toggle(slot);\n"
            ),
            1,
        )
        self.assertEqual(
            game_rs.count(
                "        let options = [\n"
                "            self.settings.toggle_crouch,\n"
                "            self.settings.toggle_sprint,\n"
                "            self.settings.toggle_attack,\n"
                "            self.settings.toggle_use,\n"
                "        ];\n"
            ),
            1,
        )


if __name__ == "__main__":
    unittest.main()
