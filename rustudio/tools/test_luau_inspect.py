"""Regressions against the real, checksum-pinned Windows deployment (no mocks).

Run: python3 -m unittest discover -s tools -p 'test_luau_inspect.py' -v
The proprietary reference ZIP is local-only and is not distributed with tests.
"""
import csv
import io
import hashlib
from pathlib import Path
import unittest
import zipfile

from inspect_client import MODEL, modules
from luau_inspect import constant, data_table, describe, instructions, parse

ARCHIVE = Path(__file__).resolve().parents[2] / "references/windows/Roblox-Windows-0.748.0.7481526-version-2c6fd5e09aaf4cfa.zip"


@unittest.skipUnless(ARCHIVE.exists(), "Requires the local official Windows reference ZIP")
class OriginalBytecodeTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with zipfile.ZipFile(ARCHIVE) as archive:
            cls.model = archive.read(MODEL)
        cls.modules = list(modules(cls.model, full_names=True))

    def test_pinned_model_and_palette_paths(self):
        self.assertEqual(hashlib.sha256(self.model).hexdigest(), "f67ad29ed3fc68bb872dfa059ad9cc7c329771c44d58a2a73865527947912003")
        self.assertEqual(len(self.modules), 4797)
        self.assertTrue(self.modules[1138][1].endswith("StyleRules/CircuitRush/DarkAttribute"))
        self.assertTrue(self.modules[1146][1].endswith("StyleRules/Default/DarkAttribute"))
        self.assertTrue(self.modules[2437][1].endswith("RbxDesignFoundations/Default/Dark"))

    def test_every_original_instruction_and_aux_boundary(self):
        for index, name, source, _, _ in self.modules:
            protos, entry = parse(source)
            self.assertLess(entry, len(protos), (index, name))
            for number, proto in enumerate(protos):
                words = sum(1 + (instruction[-1] is not None) for instruction in instructions(proto))
                self.assertEqual(words, len(proto.code), (index, name, number))

    def test_original_default_theme_at_explicit_desktop_scale(self):
        protos, _ = parse(self.modules[2437][2])
        theme = data_table(protos[0], (1,))
        self.assertEqual(theme["Color"]["Surface"]["Surface_100"], {"Color3": {"Color3": [25 / 255, 26 / 255, 31 / 255]}, "Transparency": 0})
        self.assertEqual(theme["Size"]["Size_700"], 28)
        self.assertEqual(theme["Global"]["Size_700"], 56)
        self.assertEqual(theme["Size"]["Size_1600"], 64)
        self.assertEqual(theme["Size"]["Size_1800"], 72)
        self.assertEqual(theme["Typography"]["CaptionSmall"]["FontSize"], 13)
        self.assertEqual(theme["Typography"]["CaptionSmall"]["Font"], "Enum.Font.BuilderSansMedium")
        self.assertEqual(theme["Color"]["Stroke"]["Default"]["Transparency"], 0.88)
        self.assertEqual(theme["Radius"]["Medium"], 8)
        self.assertEqual(theme["Typography"]["BodyMedium"], {"Font": "Enum.Font.BuilderSans", "FontSize": 18, "LetterSpacing": 0, "LineHeight": 1.111})
        self.assertEqual(theme["Typography"]["BodySmall"], {"Font": "Enum.Font.BuilderSans", "FontSize": 15, "LetterSpacing": 0, "LineHeight": 1.2})
        self.assertEqual((theme["Gap"]["Large"], theme["Gap"]["Medium"], theme["Padding"]["Medium"]), (16, 12, 12))
        doubled = data_table(protos[0], (2,))
        self.assertEqual(doubled["Size"]["Size_1600"], 128)
        self.assertEqual(doubled["Color"], theme["Color"])
        with self.assertRaisesRegex(ValueError, "explicit data arguments"):
            data_table(protos[0])

    def test_open_call_and_return_description(self):
        protos, _ = parse(self.modules[21][2])
        tail = list(instructions(protos[43167]))[-2:]
        self.assertEqual(describe(protos[43167], tail[0]), "R0(R1); returns=all")
        self.assertEqual(describe(protos[43167], tail[1]), "return R0..top")

    def test_more_icons_follow_the_actual_builder_migration_not_legacy_sprite_offsets(self):
        protos, entry = parse(self.modules[191][2])
        migration = data_table(protos[entry])["uiblox"]
        expected = {
            "icons/menu/shop_large": "shopping-basket",
            "icons/actions/friend_sort/my_profile": "person",
            "icons/menu/friends_large": "two-people",
            "icons/menu/groups_large": "three-people",
            "icons/menu/inventory_large": "backpack",
            "icons/menu/messages_large": "speech-bubble-align-center",
            "icons/menu/create_large": "square-code",
            "icons/menu/blog_large": "fountain-pen-nib",
            "icons/menu/education": "person-graduate",
            "icons/menu/settings_large": "gear",
            "icons/menu/about_large": "circle-i",
            "icons/menu/protection": "shield-lock",
            "icons/graphic/lock_xxlarge": "arrow-right-to-portrait-rectangle",
            "icons/navigation/pushBack": "arrow-large-left",
        }
        for key, name in expected.items():
            self.assertEqual(migration[key], {"name": name, "variant": "Regular"})
        self.assertEqual(data_table(protos[entry])["luaApps"]["LuaApp/icons/navigation/pushRight_small"],
                         {"name": "chevron-large-right", "variant": "Filled"})

    def test_settings_and_reduce_motion_follow_original_flags_fonts_toggle_and_localized_text(self):
        deferred, _ = parse(self.modules[22][2])
        bundled, _ = parse(self.modules[21][2])
        for proto, name in [(deferred[2606], "EnableRobuxTransferLimitSettings"), (bundled[673], "EnableGateNotificationPreferencesTab")]:
            self.assertIn(name, proto.constants)
            self.assertTrue(any(describe(proto, instruction) == "R3 = False; skip 0" for instruction in instructions(proto)))
        self.assertIn("showParentalSpendControls", deferred[16161].constants)
        self.assertIn("getSettingsPageType", deferred[16160].constants)
        self.assertIn("DeviceSettingsPageSetting", deferred[2681].constants)
        font, _ = parse(self.modules[4237][2])
        font_tables = [constant(font[2], index) for index, value in enumerate(font[2].constants) if isinstance(value, tuple) and value[0] == "table-values"]
        self.assertTrue(any(table.get("BaseSize") == 20.16 for table in font_tables))
        theme, _ = parse(self.modules[2437][2])
        tokens = data_table(theme[0], (1,))
        legacy = data_table(font[3], (None, tokens["Typography"], None))
        self.assertEqual(legacy["Header2"], tokens["Typography"]["TitleLarge"])
        self.assertEqual(legacy["CaptionBody"], tokens["Typography"]["BodySmall"])
        self.assertEqual(20.16 * tokens["Size"]["Size_400"] / 16, 20.16)
        self.assertAlmostEqual(20.16 * tokens["Size"]["Size_300"] / 16, 15.12)
        toggle, _ = parse(self.modules[1021][2])
        self.assertIn("Size_1100", toggle[1].constants)
        self.assertIn("Size_600", toggle[1].constants)
        knob, _ = parse(self.modules[814][2])
        self.assertIn("Size_500", knob[0].constants)
        self.assertIn("reducedMotionHeader", deferred[2828].constants)
        with zipfile.ZipFile(ARCHIVE) as archive:
            translations = list(csv.reader(io.StringIO(archive.read("ExtraContent/translations/CoreScriptLocalization.csv").decode("utf-8-sig"))))
        self.assertTrue(any(row[0] == "Feature.Accessibility.Heading.ReducedMotion" and row[3] == "Reduce motion" for row in translations))
        self.assertTrue(any(row[0] == "Feature.Accessibility.Description.ReducedMotion" and row[3] == "Stop or reduce motion effects" for row in translations))

    def test_rejects_service_calls_and_conditional_components(self):
        protos, entry = parse(self.modules[4199][2])
        with self.assertRaisesRegex(ValueError, "Not a data-only constructor.*require"):
            data_table(protos[entry])
        protos, _ = parse(self.modules[21][2])
        with self.assertRaisesRegex(ValueError, "Not a straight-line data table.*NAMECALL"):
            data_table(protos[1362])
        layout = next(constant(protos[7170], index) for index, value in enumerate(protos[7170].constants) if isinstance(value, tuple) and value[0] == "table-values")
        self.assertEqual(layout["TOP_BAR_SIZE"], 64)


if __name__ == "__main__":
    unittest.main()
