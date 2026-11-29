"""Regressions against the real, checksum-pinned Windows deployment (no mocks).

Run: python3 -m unittest discover -s tools -p 'test_luau_inspect.py' -v
The proprietary reference ZIP is local-only and is not distributed with tests.
"""
import csv
import io
import hashlib
from pathlib import Path
import json
import subprocess
import sys
import tempfile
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

    def test_optional_fonts_extract_outside_the_source_tree(self):
        tool = Path(__file__).resolve().parent / "prepare_assets.py"
        expected = {
            "BuilderSans-Regular.otf": "40a248a2229bdd7f0c8f924ef8c94356437d903ac58cf69a06217b9382e88af4",
            "BuilderSans-Medium.otf": "9f2d5253ab8ecefddfdebaef4c578eb3d1a2985589615604982d84fcabf6221d",
            "BuilderSans-Bold.otf": "30a9f5a26fd341c2b4a8ee1418b3061445c7c6ce8b4b2565b04480c1b1328af4",
            "BuilderSans-ExtraBold.otf": "0837070a1713fc7647e74ec51b80ab9d4bce6af5448117c5711bc8a139f3adf0",
            "BuilderIcons-Regular.ttf": "1124f350be399fc359e27713d8d1b295eca65c0acb32971f0bbea1baaf2df95a",
            "BuilderIcons-Filled.ttf": "eef345e97315269009f7a2bcc426f6dc03ac09a3971cb50004bcf83e9bd5963a",
        }
        with tempfile.TemporaryDirectory(prefix="rsblox-portable-fonts-") as directory:
            output = Path(directory) / "Player/.rsblox/fonts"
            portable_tool = Path(directory) / "Player/tools/prepare_assets.py"
            portable_tool.parent.mkdir(parents=True)
            portable_tool.write_bytes(tool.read_bytes())
            subprocess.run([sys.executable, str(portable_tool), str(ARCHIVE)], cwd=directory, capture_output=True, check=True)
            self.assertTrue((output / "font-manifest.json").is_file())
            subprocess.run([sys.executable, str(tool), str(ARCHIVE), "--output", str(output)], cwd=directory, capture_output=True, check=True)
            manifest = json.loads((output / "font-manifest.json").read_text(encoding="utf-8"))
            self.assertEqual(manifest["fonts"], expected)
            self.assertEqual(manifest["source"], {"archive": ARCHIVE.name})
            for filename, expected_hash in expected.items():
                self.assertEqual(hashlib.sha256((output / filename).read_bytes()).hexdigest(), expected_hash)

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

    def test_color_mode_uses_original_light_tokens_and_per_user_theme_menu(self):
        light, _ = parse(self.modules[2438][2])
        tokens = data_table(light[0], (1,))
        for group, name, rgb in [
            ("Surface", "Surface_0", (255, 255, 255)),
            ("Surface", "Surface_100", (247, 247, 248)),
            ("Surface", "Surface_300", (247, 247, 248)),
            ("ActionEmphasis", "Foreground", (247, 247, 248)),
            ("Content", "Emphasis", (32, 34, 39)),
            ("Content", "Default", (73, 77, 90)),
            ("Content", "Muted", (106, 111, 129)),
            ("State", "Hover", (27, 37, 75)),
            ("Stroke", "Emphasis", (27, 37, 75)),
        ]:
            color = tokens["Color"][group][name]
            self.assertEqual(tuple(round(value * 255) for value in color["Color3"]["Color3"]), rgb)
        self.assertEqual(tokens["Color"]["State"]["Hover"]["Transparency"], 0.92)
        self.assertEqual(tokens["Color"]["Stroke"]["Emphasis"]["Transparency"], 0.84)
        self.assertEqual(tokens["Size"]["Size_1200"], 48)
        deferred, _ = parse(self.modules[22][2])
        bundled, _ = parse(self.modules[21][2])
        render = [describe(deferred[2828], instruction) for instruction in instructions(deferred[2828])]
        self.assertLess(render.index("R44 = R44['System']"), render.index("R45 = R45['Dark']"))
        self.assertLess(render.index("R45 = R45['Dark']"), render.index("R46 = R46['Light']"))
        self.assertIn("DeviceLevelThemeLocalStorageKey", deferred[2821].constants)
        self.assertIn("decodeInternal", deferred[2821].constants)
        self.assertIn("userId", deferred[2839].constants)
        self.assertIn("setTheme", deferred[2836].constants)
        self.assertIn("isSystemThemeAvailable", bundled[50551].constants)
        constants = next(constant(bundled[50513], index) for index, value in enumerate(bundled[50513].constants)
                         if isinstance(value, tuple) and value[0] == "table-values" and "CONTEXTUAL_SLIDER_BASE_WIDTH" in constant(bundled[50513], index))
        self.assertEqual(constants["CONTEXTUAL_SLIDER_BASE_WIDTH"], 310)
        migration, entry = parse(self.modules[191][2])
        icons = data_table(migration[entry])["uiblox"]
        self.assertEqual(icons["truncate_arrows/actions_truncationExpand"], {"name": "chevron-large-down", "variant": "Regular"})
        self.assertEqual(icons["truncate_arrows/actions_truncationCollapse"], {"name": "chevron-large-up", "variant": "Regular"})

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

    def test_creator_more_tile_uses_external_creator_hub_and_tracking_defaults(self):
        deferred, _ = parse(self.modules[22][2])
        bundled, _ = parse(self.modules[21][2])
        patterns, _ = parse(self.modules[4456][2])
        self.assertIn("shouldOpenInExternalBrowser", deferred[2619].constants)
        self.assertIn("more_page", str(deferred[2619].constants))
        self.assertIn("creatorHub", bundled[50497].constants)
        self.assertIn("utm_app_version", str(bundled[50495].constants))
        self.assertIn("UAP", bundled[50495].constants)
        self.assertIn("unknown", bundled[50495].constants)
        self.assertIn("0", bundled[50495].constants)
        self.assertIn("create:", patterns[10].constants)

    def test_more_logout_routes_to_the_native_confirmation_notification(self):
        deferred, _ = parse(self.modules[22][2])
        bundled, _ = parse(self.modules[21][2])
        self.assertIn("LogoutConfirmation", deferred[2619].constants)
        self.assertIn("ACTION_LOG_OUT", bundled[64129].constants)
        self.assertIn("notificationType", deferred[4715].constants)

    def test_safety_support_legacy_list_and_help_route_follow_original(self):
        deferred, _ = parse(self.modules[22][2])
        patterns, _ = parse(self.modules[4456][2])
        page = [describe(deferred[2618], instruction) for instruction in instructions(deferred[2618])]
        legacy_help = page.index("R21 = R21['SafetySupport_Help']")
        legacy_appeals = page.index("R22 = R22['SafetySupport_ReportAppeals']", legacy_help)
        self.assertLess(legacy_help, legacy_appeals)
        self.assertIn("EnableSafetyDashboard2", deferred[2607].constants)
        self.assertIn("SafetySupportPageList", str(deferred[2661].constants))
        self.assertIn("www:help", patterns[10].constants)

    def test_avatar_navigation_uses_local_user_headshot_not_a_generic_icon(self):
        bundled, _ = parse(self.modules[21][2])
        self.assertIn("renderIcon", bundled[37595].constants)
        self.assertIn("AvatarExperienceRoot", bundled[37595].constants)
        self.assertIn("AvatarHeadshotLocalIcon", bundled[37561].constants)
        factory = [describe(bundled[37561], instruction) for instruction in instructions(bundled[37561])]
        self.assertIn("R22 = {'Size': 36.0, 'LayoutOrder': 1.0} (K42)", factory)
        initialize = [describe(bundled[37554], instruction) for instruction in instructions(bundled[37554])]
        self.assertIn("R7 = 48", initialize)
        self.assertIn("MeTabBadgeEnabled", bundled[35632].constants)
        self.assertIn("EnableAvatarHeadshotLocalIconBackgroundFix", bundled[37519].constants)
        background_flag = [describe(bundled[37519], instruction) for instruction in instructions(bundled[37519])]
        self.assertIn("R3 = False; skip 0", background_flag)
        self.assertIn("Circle", bundled[37553].constants)
        self.assertIn("PlaceHolder", bundled[37559].constants)
        self.assertIn("useShimmerAnimationWhileLoading", str(bundled[37558].constants))
        self.assertIn("shouldHandleReloads", str(bundled[37558].constants))
        self.assertIn("Eager", bundled[37558].constants)

    def test_original_game_tile_loading_and_failure_treatments(self):
        bundled, _ = parse(self.modules[21][2])
        loadable, _ = parse(self.modules[4175][2])
        skeleton, _ = parse(self.modules[957][2])
        migration, _ = parse(self.modules[191][2])
        self.assertIn("useShimmerAnimationWhileLoading", bundled[21040].constants)
        self.assertIn("showFailedStateWhenLoadingFailed", bundled[21040].constants)
        self.assertIn("PlaceHolder", loadable[2].constants)
        self.assertIn("icons/status/imageunavailable", loadable[3].constants)
        self.assertIn("reducedMotion", skeleton[2].constants)
        self.assertIn(15.0, skeleton[2].constants)
        self.assertIn(2.0, skeleton[1].constants)
        pulse, _ = parse(self.modules[1360][2])
        self.assertIn("sin", pulse[0].constants)
        dark, _ = parse(self.modules[4242][2])
        self.assertIn("PlaceHolder", dark[0].constants)
        self.assertIn("Flint", dark[0].constants)
        self.assertIn("Graphite", dark[0].constants)
        images, _ = parse(self.modules[1401][2])
        image_instructions = [describe(images[0], instruction) for instruction in instructions(images[0])]
        image_end = image_instructions.index("R0['icons/status/imageunavailable'] = R1")
        self.assertEqual(image_instructions[image_end - 5:image_end], ["R2 = Vector2.new", "R3 = 48", "R4 = 48", "R2(R3, R4); returns=1", "R1['ImageRectSize'] = R2"])
        self.assertEqual(data_table(migration[0])["uiblox"]["icons/status/imageunavailable"], {"name": "image", "variant": "Filled"})

    def test_legacy_autocomplete_types_service_and_control_geometry_follow_original(self):
        bundled, _ = parse(self.modules[21][2])
        self.assertIn("%sgames-autocomplete/v1/get-suggestion/%s", bundled[49072].constants)
        self.assertIn("%sgames-autocomplete/v2/get-suggestion/%s", bundled[49004].constants)
        entry_types = next(constant(bundled[49028], index) for index, value in enumerate(bundled[49028].constants)
                           if isinstance(value, tuple) and value[0] == "table-values")
        self.assertEqual(entry_types, {"Rich": 0, "Keyword": 1})
        self.assertIn("LuaAppSearchAutocompleteDebounceMs", bundled[49326].constants)
        self.assertIn("R3 = 200", [describe(bundled[49326], instruction) for instruction in instructions(bundled[49326])])
        self.assertIn("LuaAppAutocompleteSearchTextMaxLen", bundled[49347].constants)
        self.assertIn("R3 = 35", [describe(bundled[49347], instruction) for instruction in instructions(bundled[49347])])
        metrics = next(constant(bundled[34217], index) for index, value in enumerate(bundled[34217].constants)
                       if isinstance(value, tuple) and value[0] == "table-values" and "SEARCH_MARGIN" in constant(bundled[34217], index))
        self.assertEqual(metrics["CLEAR_IMAGE_SIZE"], 16)
        self.assertEqual(metrics["CLEAR_IMAGE_PADDING"], 6)
        self.assertEqual(metrics["CANCEL_BUTTON_PADDING"], 7)
        modern = [describe(bundled[49394], instruction) for instruction in instructions(bundled[49394])]
        self.assertIn("R7 = 36", modern)
        self.assertIn("R9 = 24", modern)
        self.assertIn("icons/actions/edit/clear_small", bundled[49411].constants)
        for value in (56, 64, 24, -112):
            self.assertTrue(any(line.endswith(f"= {value}") for line in
                                [describe(bundled[49055], instruction) for instruction in instructions(bundled[49055])]))
        for field in ("searchQuery", "canonicalTitle", "universeId"):
            self.assertIn(field, bundled[49025].constants)
        renderer = [describe(bundled[49393], instruction) for instruction in instructions(bundled[49393])]
        for property_name in ("TextColor3", "PlaceholderColor3"):
            assignment = renderer.index(f"R8['{property_name}'] = R9")
            self.assertEqual(renderer[assignment - 1], "R9 = R1['Color']")

    def test_global_search_request_and_game_schema_follow_original(self):
        deferred, _ = parse(self.modules[22][2])
        bundled, _ = parse(self.modules[21][2])
        self.assertIn("doConfirmSearch", bundled[49368].constants)
        self.assertIn("Return", bundled[49368].constants)
        self.assertIn("initialSearchText", bundled[49364].constants)
        self.assertIn("confirmSearch", bundled[49364].constants)
        self.assertIn("initialSearchText", bundled[49365].constants)
        self.assertIn("ReleaseFocus", bundled[49365].constants)
        self.assertIn("%ssearch-api/omni-search?%s", bundled[33784].constants)
        for field in ("searchQuery", "sessionId", "globalSessionId", "verticalType"):
            self.assertIn(field, deferred[15784].constants)
        self.assertIn("blended", deferred[15790].constants)
        for field in ("searchResults", "contentGroupType", "contents"):
            self.assertIn(field, deferred[15782].constants)
        for field in ("universeId", "rootPlaceId", "name", "creatorName"):
            self.assertIn(field, bundled[33364].constants)

    def test_gift_cards_external_action_and_source_override(self):
        deferred, _ = parse(self.modules[22][2])
        bundled, _ = parse(self.modules[21][2])
        patterns, _ = parse(self.modules[4456][2])
        icons, _ = parse(self.modules[191][2])
        self.assertIn("GiftCards", deferred[2619].constants)
        self.assertIn("GiftCardSourceParam", deferred[2619].constants)
        self.assertIn("more-page", deferred[2619].constants)
        self.assertIn("shouldOpenInExternalBrowser", deferred[2619].constants)
        self.assertIn("GiftCardSourceRefOverride", bundled[6165].constants)
        self.assertIn("www:giftcards?ref={source}", patterns[1].constants)
        self.assertIn("www:shopgiftcards?ref={source}", patterns[1].constants)
        migration = data_table(icons[0])
        self.assertEqual(migration["uiblox"]["icons/menu/giftcard_large"], {"name": "gift-card", "variant": "Regular"})

    def test_terms_url_uses_policy_override_and_external_browser(self):
        deferred, _ = parse(self.modules[22][2])
        patterns, _ = parse(self.modules[4456][2])
        self.assertIn("getTermsOfUseLink", deferred[2615].constants)
        self.assertIn("About_Terms", deferred[2615].constants)
        self.assertIn("www:info/terms", patterns[8].constants)
        self.assertIn("EnableGUACControlTOSPPLinks", deferred[2605].constants)
        self.assertIn("shouldOpenInExternalBrowser", deferred[2619].constants)

    def test_more_row_reserves_right_icon_width_and_truncates_split_words(self):
        deferred, _ = parse(self.modules[22][2])
        row = deferred[2635]
        self.assertIn("MORE_PAGE_ROW_PADDING_LEFT", row.constants)
        self.assertIn("MORE_PAGE_ROW_PADDING_RIGHT", row.constants)
        self.assertIn("SplitWord", row.constants)
        instructions_text = [describe(row, instruction) for instruction in instructions(row)]
        self.assertIn("R16 = 14", instructions_text)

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
