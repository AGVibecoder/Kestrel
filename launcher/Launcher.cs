// Leonida AMD Launcher: a first-run setup, a play page and a settings page.
// Every choice is saved to launcher-settings.ini (the same keys the earlier
// launcher wrote, so old settings carry over) as soon as it changes.
// Built with the .NET Framework's csc (C# 5): no string interpolation, no ?.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Shapes;
using System.Windows.Shell;
using Path = System.Windows.Shapes.Path;
using WinForms = System.Windows.Forms;

namespace GameLauncher
{
    internal static class Brand
    {
        public const string Name = "Kestrel";
        public const string Exe = "kestrel.exe";
        public const string TitleExe = "game_scarlett_master.exe";
        public const string Repo = "AGVibecoder/Kestrel";
        public const string Version = "v3.7.2";
        public const string AssetName = "Kestrel-Setup.exe";
    }

    public class Program
    {
        [STAThread]
        public static void Main()
        {
            var app = new Application();
            app.ShutdownMode = ShutdownMode.OnMainWindowClose;
            app.Run(new LauncherWindow());
        }
    }

    // One open play.log per run. Each line used to open, append to and close
    // the file (and have it scanned again); now it is one write. Others may
    // read it meanwhile (the report button, the log ZIP, Notepad).
    internal sealed class PlayLog
    {
        private static readonly Regex Ansi = new Regex(@"\x1b\[[0-9;]*m", RegexOptions.Compiled);
        private static readonly Regex Count = new Regex(@"\s*\d+\s*/\s*\d+\s*$", RegexOptions.Compiled);
        private const string Progress = "kestrel preload: ";
        private readonly object _lock = new object();
        private StreamWriter _writer;
        private string _phase;
        private DateTime _phaseLogged;

        private PlayLog(StreamWriter writer) { _writer = writer; }

        // Null when the file cannot be made: logging never stops a launch.
        internal static PlayLog Open(string path, string header)
        {
            try
            {
                Directory.CreateDirectory(System.IO.Path.GetDirectoryName(path));
                var stream = new FileStream(path, FileMode.Create, FileAccess.Write, FileShare.ReadWrite | FileShare.Delete);
                var writer = new StreamWriter(stream, new UTF8Encoding(false)) { AutoFlush = true };
                writer.Write(header);
                return new PlayLog(writer);
            }
            catch (IOException) { return null; }
            catch (UnauthorizedAccessException) { return null; }
        }

        // Older runtimes (imported builds) still colour their output.
        internal static string Plain(string line)
        {
            return line.IndexOf('\x1b') < 0 ? line : Ansi.Replace(line, "");
        }

        internal void Line(string line)
        {
            if (line == null) return;
            string plain = Plain(line);
            lock (_lock)
            {
                if (_writer == null || SkipProgress(plain)) return;
                try { _writer.WriteLine(plain); }
                catch (IOException) { }
                catch (ObjectDisposedException) { }
            }
        }

        // The runtime says its preload progress four times a second for the
        // loading screen; the file keeps each phase's first line and one
        // every 5 s ("Compiling pipelines 182 / 25124" -> phase "Compiling pipelines").
        private bool SkipProgress(string plain)
        {
            int pos = plain.IndexOf(Progress, StringComparison.Ordinal);
            if (pos < 0) return false;
            string phase = Count.Replace(plain.Substring(pos + Progress.Length), "");
            DateTime now = DateTime.UtcNow;
            if (phase == _phase && now - _phaseLogged < TimeSpan.FromSeconds(5)) return true;
            _phase = phase;
            _phaseLogged = now;
            return false;
        }

        internal void Close()
        {
            lock (_lock)
            {
                if (_writer == null) return;
                try { _writer.Dispose(); } catch (IOException) { }
                _writer = null;
            }
        }
    }

    internal enum Kind { Choice, Toggle, Text, Folder }

    internal class Choice
    {
        public readonly string Label;
        public readonly string Value;
        public Choice(string label, string value) { Label = label; Value = value; }
    }

    // One setting: its ini key, what the user reads, and its choices.
    internal class Opt
    {
        public string Key;
        public string Label;
        public string Help;
        public Kind Kind;
        public Choice[] Choices;
        public string Default;
    }

    internal static class Opts
    {
        // Left to the in-game menu: no variable is passed for it.
        public const string InGame = "In-game (F10)";
        public static readonly Dictionary<string, Opt> ByKey = new Dictionary<string, Opt>();

        private static Choice C(string label, string value) { return new Choice(label, value); }
        private static Choice C(string both) { return new Choice(both, both); }
        private static Choice G() { return new Choice("Set in game", InGame); }

        private static void Add(string key, string label, Kind kind, string def, string help, params Choice[] choices)
        {
            ByKey[key] = new Opt { Key = key, Label = label, Kind = kind, Default = def, Help = help, Choices = choices };
        }

        private static void Toggle(string key, string label, bool def, string help)
        {
            Add(key, label, Kind.Toggle, def ? "1" : "0", help, C("Off", "0"), C("On", "1"));
        }

        public static readonly List<string> EngineKeys = new List<string>();
        private static void AddEngine(string key, string label, string help, params Choice[] choices)
        {
            EngineKeys.Add(key);
            var all = new List<Choice> { G() };
            all.AddRange(choices);
            Add(key, label, Kind.Choice, InGame, help + " (saved to settings.ini).", all.ToArray());
        }
        private static void AddEngineQuality(string key, string label, string help)
        {
            AddEngine(key, label, help, C("Low", "low"), C("Medium", "medium"), C("High", "high"), C("Ultra", "ultra"));
        }
        private static void AddEngineSwitch(string key, string label, string help)
        {
            AddEngine(key, label, help, C("Off", "off"), C("On", "on"));
        }
        private static void AddEngineVals(string key, string label, string help, params string[] vals)
        {
            AddEngine(key, label, help, vals.Select(v => C(v)).ToArray());
        }

        public static Opt Get(string key) { return ByKey[key]; }
        public static readonly List<string> AtlasKeys = new List<string>();
        private static void AtlasToggle(string key, bool def)
        {
            AtlasKeys.Add(key);
            string label = key.Replace('_', ' ');
            Toggle(key, char.ToUpperInvariant(label[0]) + label.Substring(1), def, "Atlas Package option LARP_" + key.ToUpperInvariant());
        }

        static Opts()
        {
            // Game
            Add("game_dir", "Game files / exe", Kind.Folder, "",
                "Pick " + Brand.TitleExe + " directly or choose the folder holding your unpacked game files.");
            Add("console", "Console profile", Kind.Choice, "Xbox Series X",
                "Which console the game believes it runs on. Series S uses lighter settings in the game itself.",
                C("Series X", "Xbox Series X"), C("Series S", "Xbox Series S"));

            // Display
            Add("resolution", "Resolution", Kind.Choice, "Title Default",
                "For extra sharpness, try double resolution. Four times the pixels can lower FPS.\n1920×1080 → 3840×2160      •      2560×1080 → 5120×2160",
                C("Game default", "Title Default"), C("1280 x 720", "1280x720"), C("1664 x 936", "1664x936"),
                C("1920 x 1080", "1920x1080"), C("1920 x 1200", "1920x1200"), C("2560 x 1080", "2560x1080"),
                C("2560 x 1440", "2560x1440"), C("2560 x 1600", "2560x1600"), C("3440 x 1440", "3440x1440"),
                C("3840 x 1200", "3840x1200"), C("3840 x 1600", "3840x1600"), C("3840 x 2160", "3840x2160"), C("5120 x 1440", "5120x1440"),
                C("5120 x 2160", "5120x2160"));
            Add("hud_placement", "Ultrawide HUD", Kind.Choice, "centered",
                "Experimental LarpCity radar layout. Applies on next launch at ultrawide resolutions.",
                C("Centered","centered"), C("Screen edges","screen edges"), C("Custom","custom"));
            Add("hud_scale", "Radar scale", Kind.Choice, "100%",
                "Size of the lower-left radar on ultrawide displays.",
                C("50%","50%"),C("75%","75%"),C("100%","100%"),C("125%","125%"),C("150%","150%"));
            Add("hud_edge", "Custom - towards edge", Kind.Choice, "100%",
                "Custom HUD only. 0% keeps the radar in the centered 16:9 area. 100% moves it to the left edge.",
                C("0%","0%"),C("25%","25%"),C("50%","50%"),C("75%","75%"),C("100%","100%"));
            Add("hud_bottom", "Custom - bottom margin", Kind.Choice, "0%",
                "Custom HUD only. Raise the radar by a percentage of the screen height.",
                C("0%","0%"),C("2%","2%"),C("4%","4%"),C("6%","6%"),C("8%","8%"),C("10%","10%"));
            Add("display_mode", "Display mode", Kind.Choice, "borderless",
                "Borderless is a window the size of the screen: quick to alt-tab out of.",
                C("Borderless", "borderless"), C("Fullscreen", "fullscreen"), C("Windowed", "windowed"));
            Add("fps", "Frame rate cap", Kind.Choice, "off",
                "Off uses the highest supported cap (240 fps). V-Sync can still limit the frame rate.",
                C("Off (240 fps)", "off"), C("120 fps", "120"), C("60 fps", "60"), C("40 fps", "40"), C("30 fps", "30"));
            Add("desired_fps", "Desired FPS", Kind.Choice, InGame,
                "Off leaves the game's preference unchanged. A selected value applies on launch. Its effect on performance is unverified.",
                C("Off", InGame), C("30 fps", "30"), C("40 fps", "40"), C("60 fps", "60"));
            Toggle("vsync", "V-Sync", false, "No tearing; caps the frame rate at the screen's refresh rate.");
            Toggle("hdr", "HDR", false, "HDR10 output requires Windows HDR. Restart the game after changing HDR settings.");
            Add("hdr_paper_white", "HDR interface brightness", Kind.Choice, "150",
                "Brightness of the interface in nits on HDR output. Applies at startup.",
                C("80"), C("100"), C("150"), C("200"), C("250"), C("300"), C("400"), C("500"));
            Add("hdr_peak", "HDR peak brightness", Kind.Choice, "auto",
                "Peak luminance reported to the game in nits. Auto uses the Windows display reading at startup.",
                C("Auto", "auto"), C("400"), C("600"), C("800"), C("1000"), C("1400"), C("2000"), C("4000"));

            // Graphics
            Add("upscaler", "Upscaler", Kind.Choice, InGame,
                "XeSS and OptiScaler use Quality when set in game. Restart to switch. Choose AMD FSR with Native quality for a crisp 1:1 picture. FSR Native applies its own anti-aliasing. Off · 1:1 also disables that pass. Game preset renders at 67%.",
                G(), C("AMD FSR", "fsr"), C("Intel XeSS", "xess"), C("OptiScaler (XeSS input)", "optiscaler"), C("Off · 1:1", "off"), C("Game preset · 67%", "game"), C("DLSS (NVIDIA)", "dlss"), C("DittoSR", "dittosr"));
            Add("upscaler_mode", "Upscaler quality", Kind.Choice, InGame,
                "Render size while upscaling: native 1.0, ultra quality 0.77, quality 0.67, balanced 0.58, performance 0.5, ultra performance 0.33.",
                G(), C("Native", "native"), C("Ultra quality", "ultra quality"), C("Quality", "quality"),
                C("Balanced", "balanced"), C("Performance", "performance"), C("Ultra performance", "ultra performance"));
            Add("title_taa", "Game TAA", Kind.Choice, "off",
                "Temporal anti-aliasing smooths edges across frames. Available with Upscaler Off or Game preset. Applies on next launch.",
                C("Off", "off"), C("On", "on"));
            Add("sharpening", "Sharpening", Kind.Choice, InGame, "How much the upscaled picture is sharpened.",
                G(), C("Off", "off"), C("0.1"), C("0.2"), C("0.3"), C("0.4"), C("0.5"), C("0.6"), C("0.7"), C("0.8"), C("0.9"), C("1"));
            Add("frame_generation", "Frame generation", Kind.Choice, InGame,
                "We recommend Off for the most responsive controls. Choose 2× or higher for smoother motion with a compatible upscaler.",
                G(), C("Off", "off"), C("2x"), C("3x"), C("4x"));
            Add("frame_generator", "Frame generator", Kind.Choice, InGame,
                "AMD FSR makes one frame between two real ones (2x). The built-in generator goes up to 4x on any card.",
                G(), C("AMD FSR", "fsr"), C("Built-in (up to 4x)", "mvfg"), C("DLSS (NVIDIA)", "dlss"), C("DittoSR", "ditto"));
            Toggle("hudless_fg", "Keep the HUD sharp", true, "Generated frames leave the HUD out, so it does not smear.");
            Add("texture_detail", "Texture detail", Kind.Choice, InGame,
                "Coarser streamed textures save video memory: each level down takes about 3/4 off the nearest textures.",
                C("Default (set in game)", InGame), C("Full", "full"), C("One level down", "1 level down"), C("Two levels down", "2 levels down"));
            Add("texture_streaming_quality", "Texture streaming quality", Kind.Choice, "ultra",
                "How aggressively high-resolution world textures stream in. Ultra reduces pop-in (saved to settings.ini, also live in F1).",
                G(), C("Low", "low"), C("Medium", "medium"), C("High", "high"), C("Ultra", "ultra"));
            Add("max_tex_upgrades", "Texture upgrades / frame", Kind.Choice, "5",
                "Maximum texture detail upgrades the streamer makes per frame. 5 keeps Ultra textures crisp while preventing single-frame streaming hitches (saved to settings.ini, also live in F1).",
                G(), C("1"), C("2"), C("5"), C("10"), C("20"), C("40"));
            Add("exposure", "Brightness (EV)", Kind.Choice, InGame, "Shifts the picture's exposure.",
                G(), C("-1.0"), C("-0.75"), C("-0.5"), C("-0.25"), C("0.0"), C("+0.25"), C("+0.5"), C("+0.75"), C("+1.0"));
            Add("contrast", "Contrast", Kind.Choice, InGame, "Validated picture contrast multiplier (0.75 to 1.25). Works in both SDR and HDR10.",
                G(), C("0.85"), C("0.90"), C("0.95"), C("1.00"), C("1.05"), C("1.10"), C("1.15"), C("1.20"));
            Add("saturation", "Saturation", Kind.Choice, InGame, "Validated color saturation multiplier (0.50 to 1.50). Works in both SDR and HDR10.",
                G(), C("0.75"), C("0.85"), C("0.95"), C("1.00"), C("1.10"), C("1.20"), C("1.30"), C("1.40"));

            // Ray tracing & volumetrics
            Toggle("allow_rt", "Ray tracing", true,
                "On: allows hardware ray tracing. Off: disables DXR/BVH ray tracing completely (LARP_NO_RT=1) and turns Light RT off too (may darken GI/reflections).");
            Toggle("light_rt", "Light RT & Volumetrics", false,
                "Applies 5 FPS-boosting tweaks on its own: reflections low, volumetrics low, RT local shadows low, RT distant & moving shadows off (saved to settings.ini, also live in F1). Automatically turns off if Ray tracing is Off.");
            Add("rt_sun_shadows", "RT sun shadows", Kind.Choice, InGame, "Ray-traced shadows of the sun (saved to settings.ini).",
                G(), C("Low", "low"), C("Medium", "medium"), C("High", "high"), C("Ultra", "ultra"));
            Add("rt_local_shadows", "RT local shadows", Kind.Choice, InGame, "Ray-traced shadows of local lights (saved to settings.ini).",
                G(), C("Low", "low"), C("Medium", "medium"), C("High", "high"), C("Ultra", "ultra"));
            Add("rt_lod_light_shadows", "RT distant light shadows", Kind.Choice, InGame, "Ray-traced shadows of distant lights (saved to settings.ini).",
                G(), C("Off", "off"), C("On", "on"));
            Add("rt_dynamic_shadows", "RT moving shadows", Kind.Choice, InGame, "Ray-traced shadows of moving objects (saved to settings.ini).",
                G(), C("Off", "off"), C("On", "on"));
            Add("bvh_quality", "RT structure quality (BVH)", Kind.Choice, InGame, "Quality of ray-tracing acceleration structures (saved to settings.ini).",
                G(), C("Low", "low"), C("Medium", "medium"), C("High", "high"), C("Ultra", "ultra"));
            Add("reflection_quality", "Reflection quality", Kind.Choice, InGame, "Choose Default to use the game’s reflection quality, or select a specific level.",
                G(), C("Low", "low"), C("Medium", "medium"), C("High", "high"), C("Ultra", "ultra"));
            Add("gi_quality", "Global illumination", Kind.Choice, InGame, "Quality of global illumination (saved to settings.ini).",
                G(), C("Low", "low"), C("Medium", "medium"), C("High", "high"), C("Ultra", "ultra"));
            Add("volumetrics_quality", "Volumetrics quality", Kind.Choice, InGame, "Quality of volumetric fog and light shafts (saved to settings.ini).",
                G(), C("Low", "low"), C("Medium", "medium"), C("High", "high"), C("Ultra", "ultra"));
            Add("volumetrics_lighting", "Volumetric lighting", Kind.Choice, InGame, "Quality of lighting inside volumetric effects (saved to settings.ini).",
                G(), C("Low", "low"), C("Medium", "medium"), C("High", "high"), C("Ultra", "ultra"));
            Add("volumetrics_full_res", "Volumetric full resolution", Kind.Choice, InGame, "Ray-march volumetrics at unclamped full resolution (saved to settings.ini).",
                G(), C("Off", "off"), C("On", "on"));
            Toggle("weather_recovery", "Dynamic weather recovery", false, "Restore the weather cycle when scripted weather stays stuck. Experimental on supported game builds. Restart to apply. This does not force rain.");
            Add("neural", "Neural rendering", Kind.Choice, InGame,
                "DLSS 5 neural rendering over the upscaled picture, on AMD through the dlss5nr runtime. The number is the network's share of the picture's size: lower is faster. Needs an upscaler on.",
                G(), C("Off", "off"), C("0.25"), C("0.33"), C("0.5"), C("0.75"), C("1"));
            Add("neural_card", "Neural rendering for", Kind.Choice, "amd",
                "Which version of DLSS 5 neural rendering is used. AMD: the dlss5nr port for Radeon cards. NVIDIA: a placeholder, not supported yet, so neural rendering stays off. The normal DLSS upscaler for NVIDIA cards is under Upscaler.",
                C("AMD", "amd"), C("NVIDIA (not ready yet)", "nvidia"));
            Add("neural_sync", "Neural sync", Kind.Choice, InGame,
                "Every frame waits for the neural network, so nothing trails behind what moves. Costs frame rate: a lower neural resolution or the small network brings it back up.",
                G(), C("On", "on"), C("Off", "off"));
            Add("neural_style", "Neural style", Kind.Choice, InGame, "The look of the neural rendering.",
                G(), C("Default", "default"), C("Natural", "natural"), C("Cinematic", "cinematic"));
            Add("neural_strength", "Neural detail strength", Kind.Choice, InGame, "How strongly the network's detail is laid over the picture (1 = its own).",
                G(), C("0.25"), C("0.5"), C("0.75"), C("1"), C("1.25"), C("1.5"), C("2"));
            Add("neural_preset", "Neural network size", Kind.Choice, InGame, "Large: more detail, slower refreshes. Small: faster refreshes.",
                G(), C("Default", "default"), C("Large", "large"), C("Small", "small"));
            Add("neural_follow", "Neural follows motion", Kind.Choice, InGame, "Between refreshes the result follows the scene's motion (off: it trails behind moving things).",
                G(), C("On", "on"), C("Off", "off"));

            // Engine (all remaining changeable title settings from settings.rs -> settings.ini)
            // Textures & Distance LOD
            AddEngineVals("manual_mip_bias", "Texture level bias (mip bias)", "Manual texture mip bias (below 0 sharper, above 0 blurrier).", "-2", "-1", "-0.5", "0", "0.5", "1");
            AddEngineVals("tex_lod_scale_global", "Texture distance, all", "Texture detail distance scale for all textures.", "0.25", "0.5", "0.75", "1", "1.5", "2", "4");
            AddEngineVals("tex_lod_scale_buildings", "Texture distance, buildings", "Texture detail distance scale for buildings.", "0.25", "0.5", "0.75", "1", "1.5", "2", "4");
            AddEngineVals("tex_lod_scale_objects", "Texture distance, objects", "Texture detail distance scale for objects.", "0.25", "0.5", "0.75", "1", "1.5", "2", "4");
            AddEngineVals("tex_lod_scale_hd", "Texture distance, HD models", "Texture detail distance scale for high-detail models.", "0.25", "0.5", "0.75", "1", "1.5", "2", "4");
            AddEngineVals("tex_lod_scale_orphan_hd", "Texture distance, lone HD", "Texture detail distance scale for high-detail models without a parent.", "0.25", "0.5", "0.75", "1", "1.5", "2", "4");
            AddEngineVals("tex_lod_scale_mat_high", "Texture distance, high mat.", "Texture detail distance scale for high-detail materials.", "0.0625", "0.125", "0.1875", "0.25", "0.375", "0.5", "1");
            AddEngineVals("tex_lod_scale_mat_med", "Texture distance, medium mat.", "Texture detail distance scale for medium-detail materials.", "0.125", "0.25", "0.375", "0.5", "0.75", "1", "2");
            AddEngineVals("tex_lod_scale_mat_low", "Texture distance, low mat.", "Texture detail distance scale for low-detail materials.", "0.25", "0.5", "0.75", "1", "1.5", "2", "4");
            AddEngineVals("tex_lod_scale_lod", "Texture distance, distant", "Texture detail distance scale for distant models.", "0.5", "1", "1.5", "2", "3", "4", "8");
            AddEngineVals("tex_lod_scale_slod1", "Texture distance, far 1", "Texture detail distance scale for far models, level 1.", "1", "2", "3", "4", "6", "8", "16");
            AddEngineVals("tex_lod_scale_slod2", "Texture distance, far 2", "Texture detail distance scale for far models, level 2.", "2", "4", "6", "8", "12", "16", "32");
            AddEngineVals("tex_lod_scale_slod3", "Texture distance, far 3", "Texture detail distance scale for far models, level 3.", "4", "8", "12", "16", "24", "32", "64");
            AddEngineVals("tex_lod_scale_slod4", "Texture distance, far 4", "Texture detail distance scale for far models, level 4.", "8", "16", "24", "32", "48", "64", "128");
            AddEngineQuality("ped_max_texture_quality", "People texture limit", "Highest texture quality of people.");
            AddEngineQuality("ped_prop_max_texture_quality", "People props texture limit", "Highest texture quality of people's props.");
            AddEngineQuality("weapon_max_texture_quality", "Weapon texture limit", "Highest texture quality of weapons.");
            AddEngineVals("decoration_resolution_shift", "Decoration texture shift", "Resolution of decoration textures as a power-of-two shift down.", "0", "1", "2", "3");
            // Shadows
            AddEngineQuality("local_shadow_quality", "Local shadow quality", "Quality of the shadows of local lights.");
            AddEngineQuality("shadow_soft_shadows", "Soft shadows", "Quality of soft shadows.");
            AddEngineVals("directional_screen_space_shadow_quality", "Sun screen-space shadows", "Quality of the sun's screen-space shadows.", "0", "1", "2", "3");
            AddEngineQuality("shadow_alpha_shadow_quality", "See-through shadow quality", "Quality of shadows of see-through surfaces.");
            AddEngineSwitch("shadow_alpha_tinted_shadows", "Tinted see-through shadows", "Tinted shadows of see-through surfaces.");
            AddEngineQuality("shadow_grass_shadows", "Grass shadows", "Quality of grass shadows.");
            AddEngineSwitch("shadow_long_shadows", "Long shadows", "Enables long shadows.");
            AddEngineSwitch("shadow_particle_shadows", "Particle shadows", "Enables shadows cast by particles.");
            AddEngineVals("world_height_shadow_quality", "Height-map shadow quality", "Quality of the world height-map shadows.", "0", "1", "2", "3");
            // Lighting, Materials & Geometry
            AddEngineQuality("lighting_quality", "Lighting quality", "Overall lighting quality.");
            AddEngineQuality("mirror_quality", "Mirror quality", "Quality of mirror reflections.");
            AddEngineQuality("subsurface_scatter_quality", "Subsurface scattering", "Quality of subsurface scattering (skin and similar materials).");
            AddEngineQuality("tessellation", "Tessellation", "Overall tessellation level.");
            AddEngineSwitch("tree_tessellation_enabled", "Tree tessellation", "Enables tessellation on trees.");
            AddEngineQuality("pom_quality", "Parallax occlusion quality", "Quality of parallax occlusion mapping.");
            AddEngineQuality("alpha_transmission", "Light through thin surfaces", "Quality of light passing through thin surfaces (leaves, cloth).");
            AddEngineQuality("decal_quality", "Decal quality", "Quality of decals.");
            AddEngineQuality("deepsurface_quality", "Deep surface quality", "Quality of deformable deep surfaces (snow, mud, sand).");
            AddEngineQuality("imposter_quality", "Imposter quality", "Quality of distant object imposters.");
            AddEngineSwitch("damage_models_enabled", "Damage models", "Damage models of vehicles and objects.");
            AddEngineQuality("fur_display_quality", "Fur display quality", "Quality of fur rendering.");
            AddEngineQuality("hair_gpu_memory_budget", "Hair memory budget", "GPU memory budget allocated for hair.");
            AddEngineQuality("hair_simulation_quality", "Hair simulation quality", "Quality of hair simulation.");
            // Water
            AddEngineQuality("water_quality", "Water quality", "Overall water quality.");
            AddEngineQuality("water_lighting_quality", "Water lighting quality", "Quality of water lighting.");
            AddEngineQuality("water_simulation_quality", "Water simulation quality", "Quality of water simulation.");
            AddEngineQuality("water_surface_wave_sim_quality", "Water wave simulation", "Quality of water surface wave simulation.");
            AddEngineQuality("water_tessellation_quality", "Water tessellation", "Quality of water tessellation.");
            AddEngineVals("water_reflection_res_x", "Water reflection width", "Horizontal resolution of water reflections.", "256", "512", "1024", "2048");
            AddEngineVals("water_reflection_res_y", "Water reflection height", "Vertical resolution of water reflections.", "128", "256", "512", "1024");
            AddEngineSwitch("water_reflection_ssr", "Water screen-space reflection", "Screen-space reflections on water.");
            // Shading, Post-FX & Engine Queues
            AddEngineSwitch("vrs_enabled", "Variable-rate shading (VRS)", "Hardware variable-rate shading for extra GPU headroom.");
            AddEngineVals("ssro_sample_count", "Screen-space samples (SSRO)", "Samples for screen-space reflection and occlusion (lower = faster GPU).", "1", "2", "4", "8");
            AddEngineSwitch("async_compute_enabled", "Asynchronous compute", "Lets the title run work on its asynchronous compute queue.");
            AddEngineSwitch("transfer_queues_enabled", "Transfer queues", "Lets the title use its transfer queues.");
            AddEngineSwitch("motion_blur", "Motion blur", "The title's motion blur.");
            AddEngineVals("motion_blur_limit", "Motion blur limit", "Longest motion blur length (title default 16).", "4", "8", "12", "16", "24", "32");
            AddEngineVals("motion_blur_scale", "Motion blur scale", "Strength factor on motion blur length (title default 1).", "0.25", "0.5", "0.75", "1", "1.5", "2");
            AddEngineVals("gamma", "Gamma", "Picture gamma (0 to 30; title default 15 = 2.4).", "0", "2", "4", "6", "8", "10", "12", "14", "15", "16", "18", "20", "22", "24", "26", "28", "30");
            AddEngineVals("lens_flares_screen_res_div_exponent", "Lens flare resolution shift", "Lens flare resolution as a power-of-two division of the screen.", "0", "1", "2", "3", "4");
            AddEngineQuality("timecycle_quality", "Time-of-day quality", "Quality of time-of-day lighting and atmospheric effects.");
            AddEngineSwitch("map_msaa", "Map multisampling (MSAA)", "Multisampling of the in-game map.");
            AddEngineVals("sync_interval", "Sync interval", "Display refreshes per frame (used when frame-rate cap is 0).", "1", "2", "3", "4");
            AddEngineVals("scaling_mode", "Render scale (title's)", "The title's internal render scale when DLSS/FSR are off.", "1/1", "1/2", "2/3", "3/4", "4/5", "5/6", "7/8", "9/10", "11/12", "14/15", "29/30");
            AddEngine("language", "Overlay & menu language", "Language for the F1 overlay menu.",
                C("Auto", "auto"), C("English", "en"), C("Deutsch", "de"), C("Français", "fr"), C("Polski", "pl"),
                C("Türkçe", "tr"), C("简体中文", "zh-CN"), C("繁體中文", "zh-TW"), C("Español", "es"), C("Português (BR)", "pt-BR"));

            // Performance
            AtlasKeys.Add("chunks");
            Toggle("chunks", "Chunks", false, "Build nearby pipelines while moving. Turning this on switches Compile all to Standard. Selecting Compile all turns Chunks off.");
            AtlasKeys.Add("chunks_active");
            Toggle("chunks_active", "Chunk activity logs", false, "Records use over time. Works independently of the chunk loader.");
            AtlasKeys.Add("chunks_release");
            Toggle("chunks_release", "Release distant chunks", false, "Enables Chunks and releases distant pipelines. Enabling Chunks starts with release on.");
            AtlasToggle("chunks_lead", true);
            AtlasToggle("tex_links", false);
            AtlasToggle("midlayer_budget", false);
            AtlasToggle("vram_line", false);
            AtlasToggle("shader_d2", false);
            AtlasToggle("fixed_state_cache", true);
            AtlasToggle("host_ia_cache", true);
            AtlasToggle("delta_root_constants", true);
            AtlasToggle("empty_work_skip", true);
            AtlasToggle("entry_cache", true);
            AtlasToggle("upload_pool", true);
            AtlasToggle("wddm_batch", true);
            AtlasToggle("dma_copy_coalesce", true);
            AtlasKeys.Add("compute_chain");
            Toggle("compute_chain", "Compute chain", false, "Basic compute barriers. Replaces Compute chain tex.");
            AtlasKeys.Add("compute_chain_tex");
            Toggle("compute_chain_tex", "Compute chain tex", true, "Extends Compute chain to compatible textures. Replaces the basic mode.");
            AtlasKeys.Add("barrier_coalesce");
            Toggle("barrier_coalesce", "Barrier coalesce", false, "Merge consecutive barriers without deferred graphics sync. Replaces Sync after compute.");
            AtlasKeys.Add("sync_after_compute");
            Toggle("sync_after_compute", "Sync after compute", true, "Includes barrier coalescing and defers graphics sync. Replaces Barrier coalesce.");
            AtlasToggle("narrow_indirect", true);
            AtlasToggle("scoped_copy_barrier", true);
            AtlasToggle("deep_barriers", true);
            AtlasToggle("copy_batch_barriers", true);
            Toggle("opt_barrier_dedup", "Deduplicate global barriers", true, "Deduplicates and coalesces redundant global barriers per BarrierX call to cut amdxc64 flush overhead (LARP_OPT_BARRIER_DEDUP).");
            Toggle("opt_draw_fast", "Fast draw path (PSO & layout cache)", true, "Dedupes descriptor seqlock reads, caches static layout shape, and skips duplicate PSO keeps per command list (LARP_OPT_DRAW_FAST).");
            Toggle("opt_gpu_upload_staging", "4 MiB GPU_UPLOAD staging arenas", true, "Uses 4 MiB GPU_UPLOAD VRAM arenas sized for RDNA 3 Infinity Cache instead of 16 MiB system arenas (LARP_OPT_GPU_UPLOAD_STAGING).");
            Toggle("kestrel_rt_sites", "RT site tables (58 of 64)", true, "Use Thanontos’ tables for 58 programs. Six stay on bundled shaders to avoid crashes. Off restores all replacements.");
            Toggle("larp_texture_at_cache", "Texture lookup cache", true, "Reuse recent texture lookups on each CPU thread.");
            Toggle("larp_copy_memo", "Buffer lookup cache", true, "Reuse buffer lookups within each command list.");
            Toggle("larp_descriptor_stripes", "Descriptor lock striping", true, "Spread descriptor updates over more locks to reduce CPU contention.");
            AtlasKeys.Add("rt_narrow_barriers");
            Toggle("rt_narrow_barriers", "RT Narrow Barriers", true,
                "Uses scoped ray tracing build barriers. Turning this off also turns off Parallel BLAS.");
            AtlasKeys.Add("rt_parallel_blas");
            Toggle("rt_parallel_blas", "RT Parallel BLAS", true,
                "Allows independent ray tracing structures to build in parallel. Enables Ray tracing and RT Narrow Barriers.");
            AtlasToggle("smart_split", true);
            AtlasKeys.Add("chunks_atlas");
            Add("chunks_atlas", "Atlas pipeline tables", Kind.Choice, "0", "On and Atlas only enable Chunks and switch Compile all to Standard. Atlas only ignores learned cells.", C("Off", "0"), C("On", "1"), C("Atlas only", "only"));
            AtlasKeys.Add("chunks_max");
            AtlasKeys.Add("tex_atlas");
            Add("tex_atlas", "Atlas texture map", Kind.Choice, "auto", "On enables the Mid-Layer budget for texture ranking. Automatic follows the budget switch.", C("Automatic", "auto"), C("On", "1"), C("Off", "0"));
            Add("chunks_max", "Chunk pipeline limit", Kind.Text, "8000", "Maximum pipelines prepared for nearby cells.");
            Add("pipeline_mode", "Shader compiling", Kind.Choice, "compile-all",
                "Compile all keeps known pipelines in memory and turns off Chunks, Release distant chunks and Atlas pipeline tables. New content can introduce new pipelines. " +
                "Used first: builds the ones you have played with, so AMD's shader cache keeps them. Standard: each is loaded when first used.",
                C("Standard", "default"), C("Used first", "used-first"), C("Compile all", "compile-all"));
            Add("preload_threads", "Compile threads", Kind.Choice, "high",
                "How many CPU threads build shaders at the start.",
                C("High", "high"), C("Max", "max"), C("Medium", "medium"), C("Low", "low"));
            Toggle("pipeline_wait", "Anti-hitch shader wait", false, "Waits up to 8 ms for a shader being built instead of a longer stall.");
            // Atlas Package v2.2 (Atlas, Mid-Layer, Loom; GPL-3.0-or-later): shader options and queue mode.
            Add("native_f16", "Native FP16 math", Kind.Choice, "auto",
                "Use native half precision for compatible operations on supported GPUs. Auto enables it on AMD. Changing this rebuilds shaders.",
                C("Auto (AMD)", "auto"), C("On", "on"), C("Off", "off"));
            Toggle("fast_permute", "Fast byte and register selection", true,
                "Use SAS 1.6 shader translation for byte permutations and indexed reads. Changing this rebuilds shaders.");
            Add("shader_loop_exit", "Shader loop exits", Kind.Choice, "auto",
                "LARP_LOOP_EXIT: a loop stopped by its iteration limit leaves through its own exit, not a return inside the loop, so AMD's shader compiler keeps fewer registers live. " +
                "Auto turns it on for AMD cards. Changing it recompiles shaders once.",
                C("Auto (on for AMD)", "auto"), C("On", "on"), C("Off", "off"));
            Add("shader_join_edges", "Shader join edges", Kind.Choice, "auto",
                "LARP_JOIN_EDGES: empty edge blocks are dropped so a loop has one exit block, as Microsoft's compiler writes it. Exact: nothing else changes. " +
                "Auto turns it on for AMD cards. Changing it recompiles shaders once.",
                C("Auto (on for AMD)", "auto"), C("On", "on"), C("Off", "off"));
            Toggle("one_queue", "Single GPU queue", false,
                "LARP_ONE_QUEUE: the game's compute work runs on the graphics queue in submit order instead of a second queue. " +
                "The Atlas Package recommends it on PC (measured on NVIDIA); off keeps Kestrel's two queues.");
            Add("stream_budget", "Stream budget (MB)", Kind.Text, "default", "Memory for streamed assets; \"default\" lets the game choose.");
            Toggle("high_fps_detail", "High FPS tweaks (0.85 / 1.35)", false,
                "Standalone toggle for the 7 High FPS world-detail tweaks: LOD 0.85, small cull 1.35, grass 0.75, trees med, vehicle bias 0.5, HD cars 1, particles med (saved to settings.ini, also toggleable live in F1).");
            Add("lod_scale", "Object detail distance", Kind.Choice, InGame, "How far detailed models are drawn (1 = game default). Lower means fewer draws; pop-in comes closer.",
                G(), C("0.25"), C("0.5"), C("0.75"), C("0.85"), C("1"), C("1.5"), C("2"), C("4"));
            Add("small_cull", "Small object cull", Kind.Choice, InGame, "Objects smaller than this are not drawn (1 = game default). Higher means fewer draws.",
                G(), C("0"), C("0.5"), C("1"), C("1.35"), C("2"), C("4"));
            Add("grass", "Grass distance", Kind.Choice, InGame, "How far grass detail reaches (1 = game default).",
                G(), C("0.25"), C("0.5"), C("0.75"), C("1"), C("1.5"), C("2"), C("4"));
            Add("trees", "Tree quality", Kind.Choice, InGame, "Quality of trees.",
                G(), C("Low", "low"), C("Medium", "medium"), C("High", "high"), C("Ultra", "ultra"));
            Add("vehicle_bias", "Vehicle detail bias", Kind.Choice, InGame, "Higher: lower-detail car models sooner. Helps in traffic and chases.",
                G(), C("-1"), C("-0.5"), C("0"), C("0.5"), C("1"), C("1.5"), C("2"));
            Add("vehicle_hd", "High-detail vehicles", Kind.Choice, InGame, "How many cars may be in full detail at once.",
                G(), C("0"), C("1"), C("2"), C("3"), C("4"), C("6"), C("8"));
            Add("vehicle_tex", "Vehicle textures", Kind.Choice, InGame, "Highest texture quality of cars.",
                G(), C("Low", "low"), C("Medium", "medium"), C("High", "high"), C("Ultra", "ultra"));
            Add("particles", "Particle quality", Kind.Choice, InGame, "Smoke, sparks, police lights, explosions.",
                G(), C("Low", "low"), C("Medium", "medium"), C("High", "high"), C("Ultra", "ultra"));

            // Controls
            Add("controls", "Input", Kind.Choice, "auto", "Which input the game listens to.",
                C("Automatic", "auto"), C("Mouse and keyboard", "mnk"), C("Controller", "pad"));
            Add("prompts", "Button prompts", Kind.Choice, "auto", "Which buttons the game shows.",
                C("Automatic", "auto"), C("Keyboard", "keys"), C("Xbox", "xbox"), C("PlayStation", "playstation"));
            Toggle("direct_mouse", "Direct mouse camera", true, "The camera follows the mouse 1:1, with no stick smoothing.");
            Add("mouse_sens", "Mouse sensitivity", Kind.Text, "0.0015", "Camera turn per mouse count for the direct mouse camera.");
            Toggle("first_person", "Start in first person", false, "F7 switches in game.");
            Toggle("kb_driving", "Keyboard driving", false, "W and S for gas and brake.");
            Toggle("ds_triggers", "DualSense adaptive triggers", true, "Trigger resistance on a PlayStation 5 controller.");

            // Advanced
            Add("fsr_dir", "FSR folder", Kind.Folder, "", "Folder with the FSR runtime DLLs (amd_fidelityfx_*.dll). Empty: bin\\fsr.");
            Add("dlss_dir", "DLSS folder (NVIDIA)", Kind.Folder, "", "Folder with NVIDIA's DLSS upscaler and frame generation DLLs, for GeForce RTX cards. Empty: bin\\dlss.");
            Add("neural_dir", "Neural rendering folder (AMD)", Kind.Folder, "", "Folder of the dlss5nr runtime (dlss5nr_runtime.dll) or the package above it. Empty: bin\\dlss5nr.");
            Add("neural_dir_nvidia", "Neural rendering folder (NVIDIA)", Kind.Folder, "", "Placeholder: not supported yet. For NVIDIA's own DLSS 5 files later on. Empty: bin\\dlss5-nvidia.");
            Toggle("diag_log", "Diagnostic log", false, "Writes logs\\diag-*.log: one line a second and every hitch.");
            Toggle("diag_frames", "Diagnostic log: every frame", false, "A line for every frame in the diagnostic log.");
            Toggle("cpu_profile", "CPU profile", false, "Writes where CPU time goes into the diagnostic log every 30 seconds. Costs a few % of one core.");
            Add("overrides", "Extra launch variables", Kind.Text, "", "KEY=VALUE; KEY2=VALUE2. Performance rules still apply. Parallel BLAS enables RT Narrow Barriers. Alias sharing stays disabled.");
        }
    }

    internal static class Pal
    {
        public static readonly SolidColorBrush Bg = B("#09090C");
        public static readonly SolidColorBrush Rail = B("#0E0E12");
        public static readonly SolidColorBrush Panel = B("#261D34");
        public static readonly SolidColorBrush RowHover = B("#1A1A21");
        public static readonly SolidColorBrush Line = B("#43344D");
        public static readonly SolidColorBrush Input = B("#1C152A");
        public static readonly SolidColorBrush Text = B("#F4F4F5");
        public static readonly SolidColorBrush Muted = B("#D7CDE2");
        public static readonly SolidColorBrush Dim = B("#6B6B76");
        public static readonly SolidColorBrush Red = B("#CE3F73");
        public static readonly SolidColorBrush RedHover = B("#F05583");
        public static readonly SolidColorBrush RedDown = B("#C21F37");
        public static readonly SolidColorBrush Amber = B("#F5B544");
        public static readonly SolidColorBrush Green = B("#54FFE6");
        public static readonly FontFamily Ui = new FontFamily("Segoe UI");
        public static readonly FontFamily Heavy = new FontFamily("Segoe UI Black");
        public static readonly FontFamily Semi = new FontFamily("Segoe UI Semibold");

        public static SolidColorBrush B(string hex)
        {
            var b = (SolidColorBrush)new BrushConverter().ConvertFrom(hex);
            b.Freeze();
            return b;
        }

        public static Color Col(string hex) { return (Color)ColorConverter.ConvertFromString(hex); }
    }

    internal static class PerformanceRules
    {
        // A saved file has no click order. Preserve full preload and the
        // effective barrier paths that the runtime would already have used.
        internal static bool Resolve(Dictionary<string, string> settings, string changed)
        {
            bool dirty = false;
            Func<string, string> get = k => settings.ContainsKey(k) ? settings[k] : Opts.Get(k).Default;
            Action<string, string> put = (k, v) => {
                if (get(k) != v) { settings[k] = v; dirty = true; }
            };
            if (settings.Remove("native_aa")) dirty = true;
            // Migrate old profiles once. Only the frame generation selector owns the switch.
            string legacy;
            if (settings.TryGetValue("no_frame_gen", out legacy)) {
                if (changed == null && (legacy == "1" || string.Equals(legacy, "on", StringComparison.OrdinalIgnoreCase)))
                    put("frame_generation", "off");
                settings.Remove("no_frame_gen");
                dirty = true;
            }
            if (changed == "frame_generation" && get("frame_generation") != "off"
                && (get("upscaler") == "off" || get("upscaler") == "game"))
                put("upscaler", get("frame_generation") == Opts.InGame ? Opts.InGame : "fsr");
            if (get("upscaler") == "off" || get("upscaler") == "game") {
                put("upscaler_mode", get("upscaler") == "off" ? "native" : Opts.InGame);
                put("frame_generation", "off");
            }
            if (get("frame_generation") == "off") put("hudless_fg", "0");
            // A direct click takes priority. A saved RT-off profile must stay RT-off.
            if ((changed == "rt_parallel_blas" || changed == "rt_narrow_barriers") && get(changed) == "1")
                put("allow_rt", "1");
            if (get("allow_rt") == "0") {
                put("rt_narrow_barriers", "0");
                put("rt_parallel_blas", "0");
            } else if (get("rt_parallel_blas") == "1" && get("rt_narrow_barriers") == "0") {
                if (changed == "rt_narrow_barriers") put("rt_parallel_blas", "0");
                else put("rt_narrow_barriers", "1");
            }
            // Only the Mid-Layer ranker consumes the Atlas texture map.
            if (get("tex_atlas") == "1" && get("midlayer_budget") != "1") {
                if (changed == "midlayer_budget") put("tex_atlas", "auto");
                else put("midlayer_budget", "1");
            }
            bool child = (changed == "chunks_atlas" && get("chunks_atlas") != "0")
                      || (changed == "chunks_release" && get("chunks_release") == "1");
            if (child && get("chunks") != "1") {
                put("chunks", "1");
                put("chunks_release", "1");
            }
            if (changed == "chunks" && get("chunks") == "1") put("chunks_release", "1");
            if (get("pipeline_mode") == "compile-all" && get("chunks") == "1") {
                if (child || changed == "chunks") put("pipeline_mode", "default");
                else put("chunks", "0");
            }
            if (get("chunks") != "1") {
                put("chunks_release", "0");
                put("chunks_atlas", "0");
            } else if (!settings.ContainsKey("chunks_release")) put("chunks_release", "1");
            // barriers.rs uses chain || chain_tex and coalesce || sync_after_compute.
            if (get("compute_chain") == "1" && get("compute_chain_tex") == "1")
                put(changed == "compute_chain" ? "compute_chain_tex" : "compute_chain", "0");
            if (get("barrier_coalesce") == "1" && get("sync_after_compute") == "1")
                put(changed == "barrier_coalesce" ? "sync_after_compute" : "barrier_coalesce", "0");
            return dirty;
        }

        internal static string Configure21(System.Collections.Specialized.StringDictionary env, Func<string, string> get)
        {
            var note = "Kestrel 3.6.0";
            foreach (string key in new[] { "KESTREL_RT_SITES", "LARP_TEXTURE_AT_CACHE", "LARP_COPY_MEMO", "LARP_DESCRIPTOR_STRIPES" })
            {
                env[key] = get(key.ToLowerInvariant()) == "0" ? "0" : "1";
                note += " " + key + "=" + env[key];
            }
            return note + Environment.NewLine;
        }

        internal static string Prepare(System.Collections.Specialized.StringDictionary env, bool preloadOnly)
        {
            Func<string, bool> on = k => {
                string v = (env["LARP_" + k] ?? "").Trim();
                return v == "1" || v.Equals("on", StringComparison.OrdinalIgnoreCase);
            };
            // Reconcile custom overrides after they have been merged into the launch environment.
            // (Alias sharing is off in the runtime itself since 2.0: cardmem::share_pool.)
            string noRt = (env["LARP_NO_RT"] ?? "").Trim().ToLowerInvariant();
            if (on("NO_RT") || noRt == "true" || noRt == "yes") {
                env["LARP_RT_PARALLEL_BLAS"] = "0";
                env["LARP_RT_NARROW_BARRIERS"] = "0";
            } else if (on("RT_PARALLEL_BLAS")) {
                env["LARP_RT_NARROW_BARRIERS"] = "1";
            }
            if (on("TEX_ATLAS") || env["LARP_TEX_ATLAS"] == "true")
                env["LARP_MIDLAYER_BUDGET"] = "1";
            if (preloadOnly || on("PRELOAD") || on("PIPELINE_KEEP_ALL") || on("PIPELINE_BUILD_ALL"))
                env["LARP_CHUNKS"] = "0";
            if (!on("CHUNKS")) {
                env["LARP_CHUNKS_RELEASE"] = "0";
                env["LARP_CHUNKS_ATLAS"] = "0";
            }
            if (on("COMPUTE_CHAIN_TEX")) env["LARP_COMPUTE_CHAIN"] = "0";
            if (on("SYNC_AFTER_COMPUTE")) env["LARP_BARRIER_COALESCE"] = "0";
            // Only record known performance flags. Never log arbitrary environment values.
            string[] keys = { "PIPELINE_KEEP_ALL", "PIPELINE_BUILD_ALL", "PIPELINE_USED_ONLY",
                "CHUNKS", "CHUNKS_RELEASE", "CHUNKS_ACTIVE", "CHUNKS_ATLAS", "CHUNKS_LEAD",
                "COMPUTE_CHAIN", "COMPUTE_CHAIN_TEX", "BARRIER_COALESCE", "SYNC_AFTER_COMPUTE",
                "RT_NARROW_BARRIERS", "RT_PARALLEL_BLAS",
                "SHADER_D2", "MIDLAYER_BUDGET", "TEX_LINKS", "NATIVE_F16", "FAST_PERMUTE" };
            return "Performance settings: " + string.Join(" ", keys.Select(k =>
                k + "=" + (env["LARP_" + k] == null ? "auto" :
                (env["LARP_" + k] == "only" ? "only" : (on(k) ? "1" : "0")))).ToArray()) + Environment.NewLine;
        }
    }

    public partial class LauncherWindow : Window
    {
        [DllImport("dwmapi.dll", PreserveSig = true)]
        private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attr, ref int value, int size);

        private readonly string _appDir;
        private string _binDir;
        private string _appExe;
        private string _settingsIni;
        private readonly string _gameDirTxt;
        private string _optionsIni;
        private string _controlsIni;
        private string _logFile;
        private PlayLog _playLog;

        // Every setting's value by key (the ini's other keys kept as read).
        private readonly Dictionary<string, string> _s = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);

        private Process _running;
        private volatile bool _buildingCache;

        private Grid _content;
        private readonly List<Border> _navItems = new List<Border>();
        private string _page = "play";
        private string _settingsTab = "game";
        private int _setupStep;

        // Play page parts that change while the game runs.
        private Border _playButton;
        private TextBlock _playLabel;
        private TextBlock _status;
        private Button _reportButton;
        private bool _launchFailed;

        internal static void PaintReport(Button button, bool failed)
        {
            if (button == null) return;
            button.Background = failed ? Pal.Amber : Pal.Panel;
            button.Foreground = failed ? Brushes.Black : Pal.Text;
            button.FontWeight = failed ? FontWeights.Bold : FontWeights.Normal;
        }

        private void LaunchStatus(string text, Brush brush, bool failed)
        {
            _launchFailed = failed;
            PaintReport(_reportButton, failed);
            ShowStatus(text, brush);
        }
        private TextBlock _logTail;
        private string _statusText = "Ready";
        private Brush _statusBrush = Pal.Green;
        private string _logTailText = "";

        // Settings page: the description of the setting under the mouse.
        private TextBlock _helpTitle;
        private TextBlock _helpText;

        // GitHub auto-updater state.
        private TextBlock _updateLink;
        private TextBlock _versionBadge;
        private string _localVersion;
        private string _latestTag;
        private string _latestUrl;
        private bool _updateChecking;
        private bool _updateDownloading;

        public LauncherWindow() : this(false) { }
        internal LauncherWindow(bool preview)
        {
            _appDir = AppDomain.CurrentDomain.BaseDirectory.TrimEnd('\\');
            _binDir = System.IO.Path.Combine(_appDir, "bin");
            _appExe = System.IO.Path.Combine(_binDir, Brand.Exe);
            _settingsIni = System.IO.Path.Combine(_appDir, "launcher-settings.ini");
            _gameDirTxt = System.IO.Path.Combine(_appDir, "game-dir.txt");
            _optionsIni = System.IO.Path.Combine(_appDir, "options.ini");
            _controlsIni = System.IO.Path.Combine(_appDir, "controls.ini");
            _logFile = System.IO.Path.Combine(_appDir, "logs", "play.log");
            _localVersion = ReadLocalVersion();

            Title = Brand.Name + "   /   " + ("Kestrel " + Brand.Version);
            Width = 1180;
            Height = 720;
            ResizeMode = ResizeMode.CanResize;
            WindowStyle = WindowStyle.None;
            WindowStartupLocation = WindowStartupLocation.CenterScreen;
            Background = Pal.Bg;
            Foreground = Pal.Text;
            FontFamily = Pal.Ui;
            FontSize = 13;
            UseLayoutRounding = true;
            TextOptions.SetTextFormattingMode(this, TextFormattingMode.Display);
            WindowChrome.SetWindowChrome(this, new WindowChrome
            {
                CaptionHeight = 40,
                ResizeBorderThickness = new Thickness(6),
                GlassFrameThickness = new Thickness(0),
                CornerRadius = new CornerRadius(14),
                UseAeroCaptionButtons = false
            });

            string ico = System.IO.Path.Combine(_appDir, "launcher.ico");
            if (File.Exists(ico))
            {
                try { Icon = new BitmapImage(new Uri(ico, UriKind.Absolute)); } catch { }
            }

            ApplyStyles();
            if (!File.Exists(_settingsIni))
            {
                foreach (var pair in InitialSettings) _s[pair[0]] = pair[1];
                var screen = WinForms.Screen.PrimaryScreen.Bounds;
                string res = screen.Width + "x" + screen.Height;
                if (Opts.ByKey["resolution"].Choices.Any(c => c.Value == res)) _s["resolution"] = res;
            }
            if (preview) {
                foreach (var pair in InitialSettings) _s[pair[0]] = pair[1];
                _s["setup_done"] = "1";
                Content = BuildShell();
                return;
            }
            InitializeRecommended();
            LoadSettings();
            LoadGraphicsDefaults();
            if (PerformanceRules.Resolve(_s, null)) SaveSettings();
            Content = BuildShell();
            Show(Get("setup_done") == "1" ? "play" : "setup");

            SourceInitialized += delegate { DarkFrame(); UpdateLimits(); };
            LocationChanged += delegate { UpdateLimits(); };
            StateChanged += delegate { UpdateLimits(); };
            SizeChanged += delegate { UpdateLimits(); };
            Closing += (sender, e) => { if (_importing) {e.Cancel=true; Message("Wait for the import to finish.");} else SaveSettings(); };

            CleanupPendingUpdateDir();
            CheckForUpdatesAsync(false);
        }

        // ---------------------------------------------------------------- settings store

        private string Get(string key)
        {
            string v;
            if (_s.TryGetValue(key, out v)) return v;
            Opt o;
            return Opts.ByKey.TryGetValue(key, out o) ? o.Default : "";
        }

        private TextBlock _gpuMemoryLink;
        private bool GpuMemoryEnabled { get { return Get("kestrel_gpu_memory") != "0"; } }
        private string GpuMemoryLabel { get { return "GPU memory  " + (GpuMemoryEnabled ? "ON" : "OFF"); } }
        private void ToggleGpuMemory()
        {
            if (_running != null || _otherProcess != null) {
                Message("Close the game before changing GPU memory mode.");
                return;
            }
            Set("kestrel_gpu_memory", GpuMemoryEnabled ? "0" : "1");
            _gpuMemoryLink.Text = GpuMemoryLabel;
            _gpuMemoryLink.Foreground = GpuMemoryEnabled ? Pal.Text : Pal.Red;
        }

        private bool _performanceChanged;
        private void Set(string key, string value)
        {
            _s[key] = value;
            _performanceChanged = PerformanceRules.Resolve(_s, key);
            SaveSettings();
        }

        // A stored value as one of the option's own (the earlier launcher stored
        // some as their whole label, "compile-all (all at start, kept in RAM)").
        private static string Normalize(Opt o, string v)
        {
            if (o.Choices == null || o.Choices.Length == 0) return v;
            string t = (v ?? "").Trim();
            string head = t;
            int p = t.IndexOf(" (", StringComparison.Ordinal);
            if (p > 0 && t != Opts.InGame) head = t.Substring(0, p);
            foreach (var c in o.Choices)
            {
                if (string.Equals(c.Value, t, StringComparison.OrdinalIgnoreCase)) return c.Value;
                if (string.Equals(c.Value, head, StringComparison.OrdinalIgnoreCase)) return c.Value;
                if (string.Equals(c.Label, t, StringComparison.OrdinalIgnoreCase)) return c.Value;
            }
            return o.Default;
        }

        private void LoadSettings()
        {
            try
            {
                if (File.Exists(_gameDirTxt))
                {
                    var lines = File.ReadAllLines(_gameDirTxt);
                    if (lines.Length > 0 && !string.IsNullOrWhiteSpace(lines[0])) _s["game_dir"] = lines[0].Trim();
                }
                if (File.Exists(_settingsIni))
                {
                    foreach (var raw in File.ReadAllLines(_settingsIni))
                    {
                        string line = raw.Trim();
                        if (line.Length == 0 || line.StartsWith(";") || line.StartsWith("#")) continue;
                        int eq = line.IndexOf('=');
                        if (eq <= 0) continue;
                        string k = line.Substring(0, eq).Trim().ToLowerInvariant();
                        string v = line.Substring(eq + 1).Trim();
                        if (k == "keep_pipelines") { if (v == "1") _s["pipeline_mode"] = "compile-all"; continue; }
                        if (k == "hor_plus" || k == "game_dir" || k == "skip_intro") continue;
                        Opt o;
                        _s[k] = Opts.ByKey.TryGetValue(k, out o) ? Normalize(o, v) : v;
                    }
                }
                SyncGameGraphics();
            }
            catch { }
        }

        // The game writes this file from its own settings menu. Read the actual
        // per-effect values as well as the group toggles after control returns.
        private void SyncGameGraphics()
        {
            var values = ReadGameValues();
            if (values == null) return;
            foreach (var m in GameSettingMap)
            {
                string v;
                if (values.TryGetValue(m[1], out v))
                    _s[m[0]] = Normalize(Opts.Get(m[0]), v);
            }
            _s["light_rt"] = Get("allow_rt") != "0" && MatchesGroup(values, HighFpsGameIni) ? "1" : "0";
            _s["high_fps_detail"] = MatchesGroup(values, HighFpsDetailGameIni) ? "1" : "0";
        }

        private Dictionary<string,string> ReadGameValues()
        {
            try
            {
                string path = System.IO.Path.Combine(_appDir, "data", "7952987A", "settings.ini");
                if (!File.Exists(path)) return null;
                var map = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
                foreach (string raw in File.ReadAllLines(path))
                {
                    string trim = raw.Trim();
                    if (trim.Length == 0 || trim.StartsWith(";") || trim.StartsWith("#") || trim.StartsWith("[")) continue;
                    int eq = trim.IndexOf('=');
                    if (eq <= 0) continue;
                    map[trim.Substring(0, eq).Trim()] = trim.Substring(eq + 1).Trim();
                }
                return map;
            }
            catch (IOException) { return null; }
            catch (UnauthorizedAccessException) { return null; }
        }

        private static bool MatchesGroup(Dictionary<string,string> values, string[][] expected)
        {
            return expected.All(p => values.ContainsKey(p[0]) &&
                string.Equals(values[p[0]], p[1], StringComparison.OrdinalIgnoreCase));
        }

        private bool? ReadGameIniGroup(string[][] expected)
        {
            var values = ReadGameValues();
            return values == null ? (bool?)null : MatchesGroup(values, expected);
        }

        private void SaveSettings()
        {
            try
            {
                string gameDir = Get("game_dir").Trim().Trim('"');
                if (gameDir.Length > 0)
                    File.WriteAllText(_gameDirTxt, gameDir + Environment.NewLine, new UTF8Encoding(false));

                string budget = Get("stream_budget").Trim();
                if (budget.Length == 0) budget = "default";
                string fpsOpt = Get("fps");
                if (string.Equals(fpsOpt, "off", StringComparison.OrdinalIgnoreCase)) fpsOpt = "240";
                File.WriteAllText(_optionsIni,
                    "; Managed by the launcher" + Environment.NewLine +
                    "frame_rate = " + fpsOpt + Environment.NewLine +
                    "stream_budget = " + budget + Environment.NewLine, new UTF8Encoding(false));

                var keys = new List<string>();
                foreach (var k in Opts.ByKey.Keys) if (k != "game_dir") keys.Add(k);
                foreach (var k in _s.Keys) if (k != "game_dir" && !keys.Contains(k)) keys.Add(k);
                var sb = new StringBuilder();
                sb.AppendLine("; " + Brand.Name + " launcher settings (saved on every change)");
                foreach (var k in keys) if (k != "native_aa") sb.AppendLine(k + " = " + Get(k));
                File.WriteAllText(_settingsIni, sb.ToString(), new UTF8Encoding(false));
            }
            catch { }
        }

        // ---------------------------------------------------------------- window shell

        private void DarkFrame()
        {
            try
            {
                IntPtr hwnd = new WindowInteropHelper(this).Handle;
                int on = 1;
                DwmSetWindowAttribute(hwnd, 20, ref on, sizeof(int));
                int rounded=2;
                DwmSetWindowAttribute(hwnd,33,ref rounded,sizeof(int));
            }
            catch { }
        }

        private static void RoundClip(FrameworkElement element,double radius)
        {
            element.SizeChanged += delegate {
                var clip=new RectangleGeometry(new Rect(0,0,element.ActualWidth,element.ActualHeight),radius,radius);
                clip.Freeze();
                element.Clip=clip;
            };
        }

        private void ApplyStyles()
        {
            Resources[SystemColors.WindowBrushKey] = Pal.Input;
            Resources[SystemColors.WindowTextBrushKey] = Pal.Text;
            Resources[SystemColors.HighlightBrushKey] = Pal.Red;
            Resources[SystemColors.HighlightTextBrushKey] = Brushes.White;
            Resources[SystemColors.ControlBrushKey] = Pal.Panel;
            Resources[SystemColors.ControlTextBrushKey] = Pal.Text;
            Resources[typeof(TextBox)] = (Style)System.Windows.Markup.XamlReader.Parse(@"
<Style xmlns='http://schemas.microsoft.com/winfx/2006/xaml/presentation' TargetType='TextBox'>
  <Setter Property='Template'>
    <Setter.Value>
      <ControlTemplate TargetType='TextBox'>
        <Border Background='{TemplateBinding Background}' BorderBrush='{TemplateBinding BorderBrush}' BorderThickness='{TemplateBinding BorderThickness}' CornerRadius='9'>
          <ScrollViewer Name='PART_ContentHost' VerticalAlignment='{TemplateBinding VerticalContentAlignment}'/>
        </Border>
      </ControlTemplate>
    </Setter.Value>
  </Setter>
</Style>");
            Resources[typeof(ScrollBar)] = (Style)System.Windows.Markup.XamlReader.Parse(@"
<Style xmlns='http://schemas.microsoft.com/winfx/2006/xaml/presentation' TargetType='ScrollBar'>
  <Setter Property='Width' Value='6'/>
  <Setter Property='MinWidth' Value='6'/>
  <Setter Property='Template'>
    <Setter.Value>
      <ControlTemplate TargetType='ScrollBar'>
        <Track Name='PART_Track' IsDirectionReversed='True'>
          <Track.Thumb>
            <Thumb>
              <Thumb.Template>
                <ControlTemplate TargetType='Thumb'>
                  <Border Background='#8D7399' CornerRadius='3'/>
                </ControlTemplate>
              </Thumb.Template>
            </Thumb>
          </Track.Thumb>
        </Track>
      </ControlTemplate>
    </Setter.Value>
  </Setter>
</Style>");
        }

        private UIElement WindowButtons()
        {
            var row = new StackPanel
            {
                Orientation = Orientation.Horizontal,
                HorizontalAlignment = HorizontalAlignment.Right,
                VerticalAlignment = VerticalAlignment.Top
            };
            Panel.SetZIndex(row, 50);
            row.Children.Add(CaptionButton("M 0,5 L 10,5", false, delegate { WindowState = WindowState.Minimized; }));
            row.Children.Add(CaptionButton("M 0,0 L 10,0 10,10 0,10 Z", false, delegate {
                WindowState = WindowState == WindowState.Maximized ? WindowState.Normal : WindowState.Maximized;
            }));
            row.Children.Add(CaptionButton("M 0,0 L 10,10 M 10,0 L 0,10", true, delegate { Close(); }));
            return row;
        }

        private UIElement CaptionButton(string glyph, bool close, MouseButtonEventHandler click)
        {
            var b = new Border { Width = 46, Height = 36, Background = Brushes.Transparent, Cursor = Cursors.Hand };
            b.Child = new Path
            {
                Data = Geometry.Parse(glyph),
                Stroke = Pal.Muted,
                StrokeThickness = 1.2,
                Width = 10,
                Height = 10,
                Stretch = Stretch.None,
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center
            };
            WindowChrome.SetIsHitTestVisibleInChrome(b, true);
            b.MouseEnter += delegate { b.Background = close ? Pal.Red : Pal.RowHover; };
            b.MouseLeave += delegate { b.Background = Brushes.Transparent; };
            b.MouseLeftButtonUp += click;
            return b;
        }

        private UIElement RailLink(string label, MouseButtonEventHandler click)
        {
            var t = new TextBlock { Text = label, FontSize = 12.5, Foreground = Pal.Muted, Margin = new Thickness(0, 3, 0, 3), Cursor = Cursors.Hand };
            t.MouseEnter += delegate { t.Foreground = Pal.Text; };
            t.MouseLeave += delegate { t.Foreground = Pal.Muted; };
            t.MouseLeftButtonUp += click;
            return t;
        }

        private Image LogoImage(double size)
        {
            var img = new Image { Width = size, Height = size };
            RenderOptions.SetBitmapScalingMode(img, BitmapScalingMode.HighQuality);
            try
            {
                var s = typeof(LauncherWindow).Assembly.GetManifestResourceStream("logo.png");
                if (s != null)
                {
                    var bmp = new BitmapImage();
                    bmp.BeginInit();
                    bmp.StreamSource = s;
                    bmp.CacheOption = BitmapCacheOption.OnLoad;
                    bmp.EndInit();
                    bmp.Freeze();
                    img.Source = bmp;
                }
            }
            catch { }
            return img;
        }

        private List<string[]> Summary()
        {
            var list = new List<string[]>();
            list.Add(new[] { "Resolution", Label("resolution") });
            list.Add(new[] { "Display", Label("display_mode") });
            string up = Get("upscaler");
            list.Add(new[] { "Upscaler", up == Opts.InGame ? "Set in game" : Label("upscaler") + ((up == "off" || up == "game") ? "" : "  " + Label("upscaler_mode")) });
            list.Add(new[] { "Frame gen", Label("frame_generation") });
            list.Add(new[] { "Shaders", Label("pipeline_mode") });
            return list;
        }

        private string Label(string key)
        {
            var o = Opts.Get(key);
            string v = Get(key);
            foreach (var c in o.Choices) if (c.Value == v) return c.Label;
            return v;
        }

        private UIElement Chip(string name, string value)
        {
            var sp = new StackPanel { Margin = new Thickness(0, 0, 30, 0) };
            sp.Children.Add(new TextBlock { Text = name, FontSize = 11.5, Foreground = Pal.Muted });
            sp.Children.Add(new TextBlock { Text = value, FontFamily = Pal.Semi, FontSize = 15, Foreground = Pal.Text, Margin = new Thickness(0, 1, 0, 0) });
            return sp;
        }

        // The play button: a slanted block, like the logo's italic L.
        private void RefreshPlayButton()
        {
            if (_playButton == null) return;
            bool reopen = _hiddenLoading != null;
            bool running = _running != null && !reopen;
            _playLabel.FontSize = reopen ? 14 : 20;
            _playButton.IsEnabled = !running;
            _playButton.Background = running ? (Brush)Pal.Panel : SunsetBrush();
            _playButton.Cursor = running ? Cursors.Arrow : Cursors.Hand;
            _playLabel.Text = reopen ? "Show loading screen" : running ? (_buildingCache ? "BUILDING" : "RUNNING") : "PLAY";
            _playLabel.Foreground = running ? Pal.Muted : Pal.B("#150F25");
        }

        private void ShowStatus(string text, Brush brush)
        {
            _statusText = text;
            _statusBrush = brush;
            if (_status != null) { _status.Text = text; _status.Foreground = brush; }
        }

        private TextBlock TextButton(string label, MouseButtonEventHandler click)
        {
            var t = new TextBlock
            {
                Text = label,
                FontFamily = Pal.Semi,
                FontSize = 13.5,
                Foreground = Pal.Muted,
                Cursor = Cursors.Hand,
                TextDecorations = null
            };
            t.MouseEnter += delegate { t.Foreground = Pal.Text; t.TextDecorations = TextDecorations.Underline; };
            t.MouseLeave += delegate { t.Foreground = Pal.Muted; t.TextDecorations = null; };
            t.MouseLeftButtonUp += click;
            return t;
        }

        // ---------------------------------------------------------------- settings page

        private static readonly string[][] Tabs =
        {
            new[] { "game", "Game" }, new[] { "display", "Display" }, new[] { "graphics", "Graphics" },
            new[] { "engine", "Engine" }, new[] { "performance", "Performance" }, new[] { "controls", "Controls" },
            new[] { "dependencies", "Dependencies" }, new[] { "advanced", "Advanced" }
        };

        private static string[] TabKeys(string tab)
        {
            switch (tab)
            {
                case "game": return new[] { "game_dir", "console" };
                case "display": return new[] { "resolution", "hud_placement", "hud_scale", "hud_edge", "hud_bottom", "display_mode", "fps", "desired_fps", "vsync", "hdr", "hdr_paper_white", "hdr_peak" };
                case "graphics": return new[] { "upscaler", "upscaler_mode", "title_taa", "sharpening", "frame_generation", "frame_generator", "hudless_fg", "texture_detail", "texture_streaming_quality", "max_tex_upgrades", "exposure", "contrast", "saturation",
                                                "allow_rt", "light_rt", "rt_sun_shadows", "rt_local_shadows", "rt_lod_light_shadows", "rt_dynamic_shadows", "bvh_quality", "reflection_quality", "gi_quality", "volumetrics_quality", "volumetrics_lighting", "volumetrics_full_res", "weather_recovery",
                                                "neural", "neural_card", "neural_sync", "neural_style", "neural_strength", "neural_preset", "neural_follow" };
                case "engine": return Opts.EngineKeys.ToArray();
                case "performance": return new[] { "kestrel_rt_sites", "opt_barrier_dedup", "opt_draw_fast", "opt_gpu_upload_staging", "larp_texture_at_cache", "larp_copy_memo", "larp_descriptor_stripes",
                                                   "pipeline_mode", "preload_threads", "pipeline_wait", "stream_budget",
                                                   "native_f16", "fast_permute", "shader_loop_exit", "shader_join_edges", "one_queue",
                                                   "high_fps_detail", "lod_scale", "small_cull", "grass", "trees", "vehicle_bias", "vehicle_hd", "vehicle_tex", "particles" }.Concat(Opts.AtlasKeys).ToArray();
                case "controls": return new[] { "controls", "prompts", "direct_mouse", "mouse_sens", "first_person", "kb_driving", "ds_triggers" };
                default: return new[] { "fsr_dir", "dlss_dir", "neural_dir", "neural_dir_nvidia", "diag_log", "diag_frames", "cpu_profile", "overrides" };
            }
        }

        // Group headings inside a tab, before the key they precede.
        private static string GroupBefore(string key)
        {
            switch (key)
            {
                case "allow_rt": return "Ray tracing & volumetrics";
                case "neural": return "Neural rendering";
                case "manual_mip_bias": return "Textures & distance LOD";
                case "local_shadow_quality": return "Shadows";
                case "lighting_quality": return "Lighting, materials & geometry";
                case "water_quality": return "Water";
                case "vrs_enabled": return "Shading, post-FX & engine queues";
                case "high_fps_detail": return "World detail (less CPU work in busy scenes)";
                case "upscaler": return "Upscaling and frame generation";
                case "kestrel_rt_sites": return "RT site tables and RC.7 CPU settings";
                case "pipeline_mode": return "Shaders";
                case "native_f16": return "Shader performance";
                case "shader_loop_exit": return "Atlas Package (Atlas, Mid-Layer, Loom)";
                case "fsr_dir": return "Runtime folders";
                case "diag_log": return "Diagnostics";
                default: return null;
            }
        }

        private UIElement BuildSettings()
        {
            var page = new Grid();
            page.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            page.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            page.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
            page.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

            page.Children.Add(Slant(new TextBlock
            {
                Text = "Settings",
                FontFamily = Pal.Heavy,
                FontStyle = FontStyles.Italic,
                FontSize = 34,
                Margin = new Thickness(48, 36, 0, 14)
            }));

            var tabs = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(48, 0, 48, 0) };
            foreach (var t in Tabs) tabs.Children.Add(TabHeader(t[0], t[1]));
            var tabRow = new Border { BorderBrush = Pal.Line, BorderThickness = new Thickness(0, 0, 0, 1), Child = tabs };
            Grid.SetRow(tabRow, 1);
            page.Children.Add(tabRow);

            var list = new StackPanel { Margin = new Thickness(48, 14, 40, 20) };
            if (_settingsTab == "dependencies")
            {
                BuildDependenciesList(list);
            }
            else
            {
                if (_settingsTab == "display" || _settingsTab == "graphics" || _settingsTab == "performance")
                    list.Children.Add(PresetSwitcherBar());
                foreach (string key in TabKeys(_settingsTab))
                {
                    string group = GroupBefore(key);
                    if (group != null) list.Children.Add(GroupHeading(group));
                    list.Children.Add(SettingRow(Opts.Get(key), false));
                }
                if (_settingsTab == "graphics") list.Children.Add(WarningsBlock());
                if (_settingsTab == "advanced") list.Children.Add(AboutBlock());
                if (_settingsTab == "game")
                {
                    list.Children.Add(FolderCheck());
                    list.Children.Add(SavefilesCard());
                }
            }
            var scroll = new ScrollViewer { Content = list, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, Margin = new Thickness(0, 0, 8, 0) };
            Grid.SetRow(scroll, 2);
            page.Children.Add(scroll);

            var help = new StackPanel { Margin = new Thickness(48, 14, 48, 22) };
            _helpTitle = new TextBlock { FontFamily = Pal.Semi, FontSize = 13.5, Foreground = Pal.Text };
            _helpText = new TextBlock { FontSize = 12.5, Foreground = Pal.Muted, TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 3, 0, 0), MinHeight = 36 };
            help.Children.Add(_helpTitle);
            help.Children.Add(_helpText);
            var helpBox = new Border { CornerRadius=new CornerRadius(0,0,18,18), Background = Pal.B("#B3110D20"), BorderBrush = Pal.Line, BorderThickness = new Thickness(0, 1, 0, 0), Child = help };
            Grid.SetRow(helpBox, 3);
            page.Children.Add(helpBox);
            ShowHelp(null);
            return page;
        }

        private UIElement TabHeader(string tab, string label)
        {
            bool on = tab == _settingsTab;
            var text = new TextBlock
            {
                Text = label,
                FontFamily = Pal.Semi,
                FontSize = 14,
                Foreground = on ? Pal.Text : Pal.Muted,
                Margin = new Thickness(0, 0, 0, 10)
            };
            var sp = new StackPanel { Margin = new Thickness(0, 0, 26, 0), Cursor = Cursors.Hand, Background = Brushes.Transparent };
            sp.Children.Add(text);
            sp.Children.Add(new Border { Height = 3, Background = on ? Pal.Red : Brushes.Transparent, Margin = new Thickness(0, 0, 0, -1) });
            sp.MouseEnter += delegate { if (!on) text.Foreground = Pal.Text; };
            sp.MouseLeave += delegate { if (!on) text.Foreground = Pal.Muted; };
            sp.MouseLeftButtonUp += delegate { _settingsTab = tab; Show("settings"); };
            return sp;
        }

        private UIElement GroupHeading(string text)
        {
            return new TextBlock
            {
                Text = text,
                FontFamily = Pal.Semi,
                FontSize = 12.5,
                Foreground = Pal.Red,
                Margin = new Thickness(14, 22, 0, 6)
            };
        }

        private void ShowHelp(Opt o)
        {
            if (_helpTitle == null) return;
            if (o == null && _settingsTab == "dependencies")
            {
                _helpTitle.Text = "Dependency check";
                _helpText.Text = "Point at any item to see what it does and where it belongs. Required items must be present to launch the game.";
                return;
            }
            _helpTitle.Text = o == null ? "Saved as you go" : o.Label;
            _helpText.Text = o == null ? "Point at a setting to read what it does. Every change is saved right away and used at the next Play." : o.Help;
        }

        private void ShowHelpText(string title, string text)
        {
            if (_helpTitle == null) return;
            _helpTitle.Text = title;
            _helpText.Text = text;
        }

        // ---------------------------------------------------------------- dependencies tab

        private class DepItem
        {
            public string Group;
            public string Name;
            public bool Required;
            public bool Recommended;
            public bool Ok;
            public string Detail;
            public string Help;
            public string ActionLabel;
            public Action OnAction;
        }

        private static string FormatMb(long bytes)
        {
            if (bytes >= 1024 * 1024) return (bytes / (1024.0 * 1024.0)).ToString("0.0") + " MB";
            return Math.Max(1, bytes / 1024) + " KB";
        }

        private static string FindFileUpTo2(string root, string fileName)
        {
            if (string.IsNullOrEmpty(root) || !Directory.Exists(root)) return null;
            string direct = System.IO.Path.Combine(root, fileName);
            if (File.Exists(direct)) return direct;
            try
            {
                foreach (string d1 in Directory.GetDirectories(root))
                {
                    string p1 = System.IO.Path.Combine(d1, fileName);
                    if (File.Exists(p1)) return p1;
                    foreach (string d2 in Directory.GetDirectories(d1))
                    {
                        string p2 = System.IO.Path.Combine(d2, fileName);
                        if (File.Exists(p2)) return p2;
                    }
                }
            }
            catch { }
            return null;
        }

        private void OpenDirOrParent(string dir)
        {
            if (!string.IsNullOrEmpty(dir) && Directory.Exists(dir)) { OpenExplorer(dir); return; }
            if (Directory.Exists(_binDir)) { OpenExplorer(_binDir); return; }
            OpenExplorer(_appDir);
        }

        private List<DepItem> CheckDependencies()
        {
            var items = new List<DepItem>();
            string gameDir = Get("game_dir").Trim().Trim('"');
            bool hasGameDir = gameDir.Length > 0 && Directory.Exists(gameDir);

            // Required runtime
            bool exeOk = File.Exists(_appExe);
            items.Add(new DepItem
            {
                Group = "Core runtime (required)",
                Name = "Compatibility layer (" + Brand.Exe + ")",
                Required = true,
                Ok = exeOk,
                Detail = exeOk ? "Found in bin\\ (" + FormatMb(new FileInfo(_appExe).Length) + ")" : "Missing: bin\\" + Brand.Exe,
                Help = "The core executable that loads and translates the Xbox Series title on Windows. Must live in the bin\\ folder beside this launcher.",
                ActionLabel = "Open bin\\",
                OnAction = delegate { OpenDirOrParent(_binDir); }
            });

            string d3dDir = System.IO.Path.Combine(_binDir, "D3D12");
            string d3dCore = System.IO.Path.Combine(d3dDir, "D3D12Core.dll");
            string d3dDbg = System.IO.Path.Combine(d3dDir, "d3d12SDKLayers.dll");
            bool d3dOk = File.Exists(d3dCore);
            items.Add(new DepItem
            {
                Group = "Core runtime (required)",
                Name = "Direct3D 12 Agility SDK",
                Required = true,
                Ok = d3dOk,
                Detail = d3dOk
                    ? "D3D12Core.dll found" + (File.Exists(d3dDbg) ? " (debug layer included)" : "")
                    : "Missing: bin\\D3D12\\D3D12Core.dll",
                Help = "Provides the modern D3D12 features (Enhanced Barriers, GPU Upload Heaps, byte-offset buffer views) required by the GPU layer.",
                ActionLabel = "Open folder",
                OnAction = delegate { OpenDirOrParent(d3dDir); }
            });

            string srDir = System.IO.Path.Combine(_binDir, "shader-replace");
            int dxilCount = 0;
            if (Directory.Exists(srDir))
            {
                try { dxilCount = Directory.GetFiles(srDir, "*.dxil").Length; } catch { }
            }
            bool srOk = dxilCount > 0;
            items.Add(new DepItem
            {
                Group = "Core runtime (required)",
                Name = "Replacement shaders (shader-replace)",
                Required = true,
                Ok = srOk,
                Detail = srOk ? dxilCount + " DXIL shaders found in bin\\shader-replace\\" : "Missing or empty: bin\\shader-replace\\",
                Help = "Pre-patched DXIL shaders required by the compatibility layer. Without this folder the game refuses to start.",
                ActionLabel = "Open folder",
                OnAction = delegate { OpenDirOrParent(srDir); }
            });

            string sys32 = Environment.GetFolderPath(Environment.SpecialFolder.System);
            string[] vcDlls = { "vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll" };
            var vcMissing = new List<string>();
            bool vcInBin = true;
            foreach (string dll in vcDlls)
            {
                bool inBin = File.Exists(System.IO.Path.Combine(_binDir, dll));
                bool inSys = File.Exists(System.IO.Path.Combine(sys32, dll));
                if (!inBin) vcInBin = false;
                if (!inBin && !inSys) vcMissing.Add(dll);
            }
            bool vcOk = vcMissing.Count == 0;
            items.Add(new DepItem
            {
                Group = "Core runtime (required)",
                Name = "Visual C++ Runtime (x64)",
                Required = true,
                Ok = vcOk,
                Detail = vcOk
                    ? (vcInBin ? "Bundled in bin\\ (all 3 DLLs present)" : "Available from Windows System32")
                    : "Missing: " + string.Join(", ", vcMissing.ToArray()),
                Help = "Microsoft Visual C++ 2015-2022 Redistributable (x64) DLLs (vcruntime140, vcruntime140_1, msvcp140). Bundled in bin\\ for portable use.",
                ActionLabel = "Open bin\\",
                OnAction = delegate { OpenDirOrParent(_binDir); }
            });

            // Game files
            string titleExe = hasGameDir ? System.IO.Path.Combine(gameDir, Brand.TitleExe) : "";
            bool titleOk = hasGameDir && File.Exists(titleExe);
            items.Add(new DepItem
            {
                Group = "Game files (required)",
                Name = "Game executable (" + Brand.TitleExe + ")",
                Required = true,
                Ok = titleOk,
                Detail = titleOk ? "Found in game folder" : (hasGameDir ? "Not found in " + gameDir : "Game folder not set yet"),
                Help = "Your own unpacked Xbox Series copy of the game. Choose its folder in Settings > Game or Setup.",
                ActionLabel = hasGameDir ? "Open folder" : "Set folder",
                OnAction = delegate
                {
                    if (hasGameDir) OpenExplorer(gameDir);
                    else { _settingsTab = "game"; Show("settings"); }
                }
            });

            string ttdbPath = hasGameDir ? System.IO.Path.Combine(gameDir, "data", "ttdb", "graphics", "ttdb_graphics.ttpf") : "";
            bool ttdbOk = hasGameDir && File.Exists(ttdbPath);
            items.Add(new DepItem
            {
                Group = "Game files (required)",
                Name = "Graphics texture DB (ttdb_graphics.ttpf)",
                Required = true,
                Ok = ttdbOk,
                Detail = ttdbOk
                    ? "Found (" + FormatMb(new FileInfo(ttdbPath).Length) + ")"
                    : (hasGameDir ? "Missing: data\\ttdb\\graphics\\ttdb_graphics.ttpf" : "Set the game folder first"),
                Help = "Required texture database file. If this file is missing from a repack, the game crashes with code -2147483645 right after the title screen.",
                ActionLabel = hasGameDir ? "Open folder" : "Set folder",
                OnAction = delegate
                {
                    if (hasGameDir) OpenDirOrParent(System.IO.Path.Combine(gameDir, "data", "ttdb", "graphics"));
                    else { _settingsTab = "game"; Show("settings"); }
                }
            });

            string appdataPath = hasGameDir ? System.IO.Path.Combine(gameDir, "appdata0.rpf") : "";
            bool appdataOk = hasGameDir && File.Exists(appdataPath);
            items.Add(new DepItem
            {
                Group = "Game files (required)",
                Name = "Base archive (appdata0.rpf)",
                Required = true,
                Ok = appdataOk,
                Detail = appdataOk
                    ? "Found (" + FormatMb(new FileInfo(appdataPath).Length) + ")"
                    : (hasGameDir ? "Missing: appdata0.rpf next to " + Brand.TitleExe : "Set the game folder first"),
                Help = "Must sit in the exact same folder as " + Brand.TitleExe + ". If missing or renamed, the game crashes at Frame 0.",
                ActionLabel = hasGameDir ? "Open folder" : "Set folder",
                OnAction = delegate
                {
                    if (hasGameDir) OpenExplorer(gameDir);
                    else { _settingsTab = "game"; Show("settings"); }
                }
            });

            // Upscalers & optional runtimes
            string fsrDir = FolderOr("fsr_dir", "fsr");
            bool fsrLoader = File.Exists(System.IO.Path.Combine(fsrDir, "amd_fidelityfx_loader_dx12.dll"));
            bool fsrUp = File.Exists(System.IO.Path.Combine(fsrDir, "amd_fidelityfx_upscaler_dx12.dll"));
            bool fsrFg = File.Exists(System.IO.Path.Combine(fsrDir, "amd_fidelityfx_framegeneration_dx12.dll"));
            bool fsrOk = fsrLoader && fsrUp;
            items.Add(new DepItem
            {
                Group = "Upscalers and optional runtimes",
                Name = "AMD FidelityFX FSR",
                Required = false,
                Recommended = true,
                Ok = fsrOk,
                Detail = fsrOk
                    ? "Loader + Upscaler" + (fsrFg ? " + Frame Gen" : "") + " found"
                    : "Missing amd_fidelityfx_loader_dx12.dll / upscaler DLL in " + fsrDir,
                Help = "Recommended for AMD GPUs. Put AMD FidelityFX DX12 DLLs in bin\\fsr\\ or pick a custom folder in Settings > Advanced.",
                ActionLabel = "Open folder",
                OnAction = delegate { OpenDirOrParent(fsrDir); }
            });

            string dlssDir = FolderOr("dlss_dir", "dlss");
            bool dlssSr = File.Exists(System.IO.Path.Combine(dlssDir, "nvngx_dlss.dll"));
            bool dlssFg = File.Exists(System.IO.Path.Combine(dlssDir, "nvngx_dlssg.dll"));
            items.Add(new DepItem
            {
                Group = "Upscalers and optional runtimes",
                Name = "NVIDIA DLSS (RTX cards)",
                Required = false,
                Ok = dlssSr,
                Detail = dlssSr
                    ? "DLSS" + (dlssFg ? " + Frame Gen" : "") + " found"
                    : "Not installed (only needed for NVIDIA GeForce RTX GPUs)",
                Help = "Optional. Only used on NVIDIA GeForce RTX cards (nvngx_dlss.dll, nvngx_dlssg.dll in bin\\dlss\\). AMD GPUs do not need this.",
                ActionLabel = "Open folder",
                OnAction = delegate { OpenDirOrParent(dlssDir); }
            });

            string nrDir = FolderOr("neural_dir", "dlss5nr");
            string nrDll = FindFileUpTo2(nrDir, "dlss5nr_runtime.dll");
            bool nrOk = nrDll != null;
            items.Add(new DepItem
            {
                Group = "Upscalers and optional runtimes",
                Name = "Neural rendering runtime (dlss5nr)",
                Required = false,
                Ok = nrOk,
                Detail = nrOk
                    ? "dlss5nr_runtime.dll found"
                    : "Not found in " + nrDir + " (optional, only if Neural rendering is on)",
                Help = "Optional AMD DLSS 5 neural rendering runtime (dlss5nr_runtime.dll). Only needed if you enable Neural rendering in Graphics.",
                ActionLabel = "Open folder",
                OnAction = delegate { OpenDirOrParent(nrDir); }
            });

            string sdlDll = System.IO.Path.Combine(_binDir, "SDL3.dll");
            bool sdlOk = File.Exists(sdlDll);
            items.Add(new DepItem
            {
                Group = "Upscalers and optional runtimes",
                Name = "SDL3 gamepad runtime (SDL3.dll)",
                Required = false,
                Ok = sdlOk,
                Detail = sdlOk
                    ? "Found in bin\\SDL3.dll"
                    : "Not present (optional: XInput + native DualSense HID still work)",
                Help = "Optional SDL3 controller backend in bin\\SDL3.dll. DualSense USB/Bluetooth and XInput controllers work without it.",
                ActionLabel = "Open bin\\",
                OnAction = delegate { OpenDirOrParent(_binDir); }
            });

            return items;
        }

        private void BuildDependenciesList(StackPanel list)
        {
            var items = CheckDependencies();
            int missingReq = 0;
            foreach (var d in items) if (d.Required && !d.Ok) missingReq++;

            var bar = new Grid { Margin = new Thickness(14, 4, 10, 8) };
            bar.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            bar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            var summary = new TextBlock
            {
                Text = missingReq == 0
                    ? "All required dependencies are present and ready."
                    : missingReq + " required " + (missingReq == 1 ? "dependency is" : "dependencies are") + " missing.",
                FontFamily = Pal.Semi,
                FontSize = 13.5,
                Foreground = missingReq == 0 ? Pal.Green : Pal.Red,
                VerticalAlignment = VerticalAlignment.Center
            };
            bar.Children.Add(summary);

            var refreshBtn = new Border
            {
                CornerRadius = new CornerRadius(10),
                Height = 32,
                Padding = new Thickness(14, 0, 14, 0),
                Background = Pal.Panel,
                BorderBrush = Pal.Line,
                BorderThickness = new Thickness(1),
                Cursor = Cursors.Hand,
                Child = new TextBlock { Text = "Refresh", FontFamily = Pal.Semi, FontSize = 12.5, Foreground = Pal.Text, VerticalAlignment = VerticalAlignment.Center }
            };
            refreshBtn.MouseEnter += delegate { refreshBtn.Background = Pal.RowHover; refreshBtn.BorderBrush = Pal.Dim; };
            refreshBtn.MouseLeave += delegate { refreshBtn.Background = Pal.Panel; refreshBtn.BorderBrush = Pal.Line; };
            refreshBtn.MouseLeftButtonUp += delegate { Show("settings"); };
            Grid.SetColumn(refreshBtn, 1);
            bar.Children.Add(refreshBtn);

            list.Children.Add(new Border
            {
                CornerRadius = new CornerRadius(10),
                Background = Pal.Panel,
                BorderBrush = missingReq == 0 ? Pal.Line : Pal.Red,
                BorderThickness = new Thickness(1),
                Padding = new Thickness(4, 8, 4, 8),
                Margin = new Thickness(0, 0, 0, 6),
                Child = bar
            });

            string currentGroup = null;
            foreach (var d in items)
            {
                if (d.Group != currentGroup)
                {
                    currentGroup = d.Group;
                    list.Children.Add(GroupHeading(currentGroup));
                }
                list.Children.Add(DepRow(d));
            }
        }

        private UIElement DepRow(DepItem d)
        {
            var g = new Grid { Margin = new Thickness(0, 1, 0, 1) };
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(116) });
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            string badgeText = d.Ok ? "OK" : (d.Required ? "MISSING" : (d.Recommended ? "RECOMMENDED" : "OPTIONAL"));
            Brush badgeColor = d.Ok ? Pal.Green : (d.Required ? Pal.Red : (d.Recommended ? Pal.Amber : Pal.Muted));
            var badge = new Border
            {
                CornerRadius = new CornerRadius(10),
                Height = 22,
                HorizontalAlignment = HorizontalAlignment.Left,
                VerticalAlignment = VerticalAlignment.Center,
                Margin = new Thickness(14, 0, 0, 0),
                Padding = new Thickness(7, 0, 7, 0),
                Background = Pal.Input,
                BorderBrush = badgeColor,
                BorderThickness = new Thickness(1),
                Child = new TextBlock
                {
                    Text = badgeText,
                    FontFamily = Pal.Semi,
                    FontSize = 10,
                    Foreground = badgeColor,
                    VerticalAlignment = VerticalAlignment.Center
                }
            };
            g.Children.Add(badge);

            var info = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(10, 0, 16, 0) };
            info.Children.Add(new TextBlock { Text = d.Name, FontSize = 13.5, Foreground = Pal.Text });
            info.Children.Add(new TextBlock { Text = d.Detail, FontSize = 11.5, Foreground = d.Ok ? Pal.Muted : badgeColor, TextTrimming = TextTrimming.CharacterEllipsis, Margin = new Thickness(0, 2, 0, 0) });
            Grid.SetColumn(info, 1);
            g.Children.Add(info);

            var act = new Border
            {
                CornerRadius = new CornerRadius(10),
                Height = 32,
                MinWidth = 96,
                Padding = new Thickness(12, 0, 12, 0),
                Background = Pal.Panel,
                BorderBrush = Pal.Line,
                BorderThickness = new Thickness(1),
                Cursor = Cursors.Hand,
                VerticalAlignment = VerticalAlignment.Center,
                Child = new TextBlock { Text = d.ActionLabel, FontFamily = Pal.Semi, FontSize = 12, Foreground = Pal.Text, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center }
            };
            act.MouseEnter += delegate { act.Background = Pal.RowHover; act.BorderBrush = Pal.Dim; };
            act.MouseLeave += delegate { act.Background = Pal.Panel; act.BorderBrush = Pal.Line; };
            act.MouseLeftButtonUp += delegate { if (d.OnAction != null) d.OnAction(); };
            Grid.SetColumn(act, 2);
            g.Children.Add(act);

            var row = new Border
            {
                CornerRadius = new CornerRadius(10),
                Child = g,
                Background = Brushes.Transparent,
                MinHeight = 52,
                Padding = new Thickness(0, 6, 10, 6)
            };
            var accent = new Border { Width = 3, Background = Pal.Red, HorizontalAlignment = HorizontalAlignment.Left, Visibility = Visibility.Hidden };
            var holder = new Grid();
            holder.Children.Add(row);
            holder.Children.Add(accent);
            holder.MouseEnter += delegate { row.Background = Pal.RowHover; accent.Visibility = Visibility.Visible; ShowHelpText(d.Name, d.Help); };
            holder.MouseLeave += delegate { row.Background = Brushes.Transparent; accent.Visibility = Visibility.Hidden; };
            return holder;
        }

        // One setting: its name (and in the setup its description) on the left,
        // its control on the right.
        private UIElement SettingRow(Opt o, bool inlineHelp)
        {
            var g = new Grid { Margin = new Thickness(0, 1, 0, 1) };
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(o.Kind == Kind.Folder ? 400 : 290) });

            var left = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(14, 0, 16, 0) };
            left.Children.Add(new TextBlock { Text = o.Label, FontSize = 14, Foreground = Pal.Text });
            if (inlineHelp)
                left.Children.Add(new TextBlock { Text = o.Help, FontSize = 11.5, Foreground = Pal.Muted, TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 2, 0, 0) });
            g.Children.Add(left);

            UIElement control;
            switch (o.Kind)
            {
                case Kind.Text: control = TextField(o); break;
                case Kind.Folder: control = FolderField(o); break;
                default: control = Selector(o); break;
            }
            bool fixedScale = Get("upscaler") == "off" || Get("upscaler") == "game";
            if (o.Key == "title_taa" && !fixedScale) {
                control = new TextBlock { Text = "Requires Off or Game preset", Foreground = Pal.Muted,
                    VerticalAlignment = VerticalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Center };
            }
            if (o.Key == "upscaler_mode" && fixedScale) {
                control = new TextBlock { Text = Get("upscaler") == "off" ? "Native · 100%" : "Game · 67%",
                    Foreground = Pal.Muted, VerticalAlignment = VerticalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Center };
            }
            if (Get("frame_generation") == "off" && (o.Key == "frame_generator" || o.Key == "hudless_fg")) {
                control.IsEnabled = false;
                control.Opacity = 0.45;
            }
            Grid.SetColumn(control, 1);
            g.Children.Add(control);

            var row = new Border
            {
                CornerRadius = new CornerRadius(10),
                Child = g,
                Background = Brushes.Transparent,
                MinHeight = inlineHelp ? 58 : 46,
                Padding = new Thickness(0, inlineHelp ? 8 : 4, 10, inlineHelp ? 8 : 4)
            };
            var accent = new Border { Width = 3, Background = Pal.Red, HorizontalAlignment = HorizontalAlignment.Left, Visibility = Visibility.Hidden };
            var holder = new Grid();
            holder.Children.Add(row);
            holder.Children.Add(accent);
            holder.MouseEnter += delegate { row.Background = Pal.RowHover; accent.Visibility = Visibility.Visible; ShowHelp(o); };
            holder.MouseLeave += delegate { row.Background = Brushes.Transparent; accent.Visibility = Visibility.Hidden; };
            return holder;
        }

        // Every choice of a setting in a list under its picker.
        private void OpenList(FrameworkElement under, Opt o, Action<string> pick)
        {
            var items = new StackPanel();
            var popup = new Popup { PlacementTarget = under, Placement = PlacementMode.Bottom, StaysOpen = false, Width = under.ActualWidth };
            string now = Get(o.Key);
            foreach (var c in o.Choices)
            {
                var choice = c;
                bool on = choice.Value == now;
                string label = DisplayChoiceLabel(o, choice);
                var item = new Border
                {
                    CornerRadius = new CornerRadius(10),
                    Height = 32,
                    Background = Brushes.Transparent,
                    Cursor = Cursors.Hand,
                    Child = new TextBlock
                    {
                        Text = label,
                        FontFamily = Pal.Semi,
                        FontSize = 13,
                        Foreground = on ? Pal.Red : Pal.Text,
                        HorizontalAlignment = HorizontalAlignment.Center,
                        VerticalAlignment = VerticalAlignment.Center
                    }
                };
                item.MouseEnter += delegate { item.Background = Pal.Line; };
                item.MouseLeave += delegate { item.Background = Brushes.Transparent; };
                item.MouseLeftButtonUp += delegate { popup.IsOpen = false; pick(choice.Value); };
                items.Children.Add(item);
            }
            popup.Child = new Border
            {
                CornerRadius = new CornerRadius(10),
                Background = Pal.Panel,
                BorderBrush = Pal.Dim,
                BorderThickness = new Thickness(1),
                MaxHeight = 330,
                Child = new ScrollViewer { Content = items, VerticalScrollBarVisibility = ScrollBarVisibility.Auto }
            };
            popup.IsOpen = true;
        }

        // < value >: the arrows (or the arrow keys) step through the choices, a click lists them.
        private UIElement Selector(Opt o)
        {
            var g = new Grid { Height = 36, Background = Pal.Input, Cursor = Cursors.Hand, Focusable = true, FocusVisualStyle = null };
            RoundClip(g,9);
            g.GotKeyboardFocus += delegate { g.Background = Pal.RowHover; };
            g.LostKeyboardFocus += delegate { g.Background = Pal.Input; };
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(38) });
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(38) });
            var frame = new Border { CornerRadius=new CornerRadius(9), BorderBrush = Pal.Line, BorderThickness = new Thickness(1), IsHitTestVisible = false };
            Grid.SetColumnSpan(frame, 3);
            g.Children.Add(frame);

            var value = new TextBlock
            {
                FontFamily = Pal.Semi,
                FontSize = 13.5,
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center,
                TextTrimming = TextTrimming.CharacterEllipsis
            };
            Grid.SetColumn(value, 1);
            g.Children.Add(value);

            var dots = new StackPanel
            {
                Orientation = Orientation.Horizontal,
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Bottom,
                Margin = new Thickness(0, 0, 0, 4),
                IsHitTestVisible = false
            };
            if (o.Choices.Length <= 8)
            {
                Grid.SetColumn(dots, 1);
                g.Children.Add(dots);
            }

            Action refresh = delegate
            {
                string v = Get(o.Key);
                int at = Array.FindIndex(o.Choices, c => c.Value == v);
                if (at < 0) at = 0;
                value.Text = DisplayChoiceLabel(o, o.Choices[at]);
                value.Foreground = o.Choices[at].Value == Opts.InGame ? Pal.Muted : Pal.Text;
                dots.Children.Clear();
                if (o.Choices.Length <= 8)
                    for (int i = 0; i < o.Choices.Length; i++)
                        dots.Children.Add(new Border { Width = 10, Height = 2, Margin = new Thickness(1.5, 0, 1.5, 0), Background = i == at ? Pal.Red : Pal.Line });
            };
            Action<int> step = delegate(int d)
            {
                string v = Get(o.Key);
                int at = Array.FindIndex(o.Choices, c => c.Value == v);
                if (at < 0) at = 0;
                at = (at + d + o.Choices.Length) % o.Choices.Length;
                Set(o.Key, o.Choices[at].Value);
                refresh();
                OnChanged(o.Key);
            };

            var leftArrow = Arrow("M 6,0 L 0,6 L 6,12", delegate { step(-1); });
            var rightArrow = Arrow("M 0,0 L 6,6 L 0,12", delegate { step(1); });
            Grid.SetColumn(rightArrow, 2);
            g.Children.Add(leftArrow);
            g.Children.Add(rightArrow);
            // A click on the value lists every choice. (No mouse wheel: scrolling
            // the page over a setting would change it.)
            var middle = new Border { Background = Brushes.Transparent };
            Grid.SetColumn(middle, 1);
            g.Children.Add(middle);
            middle.MouseLeftButtonUp += delegate
            {
                OpenList(g, o, delegate(string picked) { Set(o.Key, picked); refresh(); OnChanged(o.Key); });
            };
            g.KeyDown += (s, e) =>
            {
                if (e.Key == Key.Left) { step(-1); e.Handled = true; }
                if (e.Key == Key.Right) { step(1); e.Handled = true; }
            };
            g.MouseEnter += delegate { frame.BorderBrush = Pal.Dim; };
            g.MouseLeave += delegate { frame.BorderBrush = Pal.Line; };
            refresh();
            return g;
        }

        private UIElement Arrow(string data, Action click)
        {
            var path = new Path
            {
                Data = Geometry.Parse(data),
                Stroke = Pal.Muted,
                StrokeThickness = 1.8,
                StrokeStartLineCap = PenLineCap.Round,
                StrokeEndLineCap = PenLineCap.Round,
                StrokeLineJoin = PenLineJoin.Round,
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center
            };
            var b = new Border { Background = Brushes.Transparent, Child = path };
            b.MouseEnter += delegate { path.Stroke = Pal.Red; };
            b.MouseLeave += delegate { path.Stroke = Pal.Muted; };
            b.MouseLeftButtonUp += (s, e) => { click(); e.Handled = true; };
            return b;
        }

        private TextBox Box(string text)
        {
            var t = new TextBox
            {
                Text = text,
                Height = 36,
                Background = Pal.Input,
                Foreground = Pal.Text,
                CaretBrush = Brushes.White,
                BorderBrush = Pal.Line,
                BorderThickness = new Thickness(1),
                Padding = new Thickness(10, 0, 10, 0),
                VerticalContentAlignment = VerticalAlignment.Center,
                FontSize = 13
            };
            t.GotFocus += delegate { t.BorderBrush = Pal.Red; };
            t.LostFocus += delegate { t.BorderBrush = Pal.Line; };
            return t;
        }

        private UIElement TextField(Opt o)
        {
            var t = Box(Get(o.Key));
            t.TextChanged += delegate { Set(o.Key, t.Text.Trim()); OnChanged(o.Key); };
            return t;
        }

        private static string NormalizeGameDir(string raw)
        {
            string s = (raw ?? "").Trim().Trim('"');
            if (s.EndsWith(".exe", StringComparison.OrdinalIgnoreCase))
            {
                string parent = System.IO.Path.GetDirectoryName(s);
                if (!string.IsNullOrEmpty(parent)) return parent;
            }
            return s;
        }

        private UIElement FolderField(Opt o)
        {
            bool isGame = o.Key == "game_dir";
            var g = new Grid();
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            if (isGame) g.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            var t = Box(Get(o.Key));
            t.TextChanged += delegate
            {
                string val = isGame ? NormalizeGameDir(t.Text) : t.Text.Trim().Trim('"');
                Set(o.Key, val);
                OnChanged(o.Key);
            };
            g.Children.Add(t);

            if (isGame)
            {
                var pickExe = new Border
                {
                    CornerRadius = new CornerRadius(9),
                    Margin = new Thickness(8, 0, 0, 0),
                    Height = 36,
                    Padding = new Thickness(12, 0, 12, 0),
                    Background = Pal.Red,
                    BorderBrush = Pal.Red,
                    BorderThickness = new Thickness(1),
                    Cursor = Cursors.Hand,
                    Child = new TextBlock { Text = "Pick exe", FontFamily = Pal.Semi, Foreground = Brushes.White, VerticalAlignment = VerticalAlignment.Center }
                };
                pickExe.MouseEnter += delegate { pickExe.Background = Pal.RedHover; pickExe.BorderBrush = Pal.RedHover; };
                pickExe.MouseLeave += delegate { pickExe.Background = Pal.Red; pickExe.BorderBrush = Pal.Red; };
                pickExe.MouseLeftButtonUp += delegate
                {
                    using (var dlg = new WinForms.OpenFileDialog())
                    {
                        dlg.Title = "Select " + Brand.TitleExe;
                        dlg.Filter = Brand.TitleExe + "|" + Brand.TitleExe + "|Executables (*.exe)|*.exe|All files (*.*)|*.*";
                        string cur = NormalizeGameDir(t.Text);
                        if (Directory.Exists(cur)) dlg.InitialDirectory = cur;
                        if (dlg.ShowDialog() == WinForms.DialogResult.OK)
                        {
                            string dir = System.IO.Path.GetDirectoryName(dlg.FileName);
                            if (!string.IsNullOrEmpty(dir)) t.Text = dir;
                        }
                    }
                };
                Grid.SetColumn(pickExe, 1);
                g.Children.Add(pickExe);
            }

            var browse = new Border
            {
                CornerRadius = new CornerRadius(9),
                Margin = new Thickness(8, 0, 0, 0),
                Height = 36,
                Padding = new Thickness(isGame ? 12 : 16, 0, isGame ? 12 : 16, 0),
                Background = Pal.Panel,
                BorderBrush = Pal.Line,
                BorderThickness = new Thickness(1),
                Cursor = Cursors.Hand,
                Child = new TextBlock { Text = isGame ? "Folder" : "Browse", FontFamily = Pal.Semi, VerticalAlignment = VerticalAlignment.Center }
            };
            browse.MouseEnter += delegate { browse.Background = Pal.RowHover; };
            browse.MouseLeave += delegate { browse.Background = Pal.Panel; };
            browse.MouseLeftButtonUp += delegate
            {
                using (var dlg = new WinForms.FolderBrowserDialog())
                {
                    dlg.Description = isGame ? "Choose the folder that holds " + Brand.TitleExe : "Choose the " + o.Label.ToLowerInvariant();
                    string cur = isGame ? NormalizeGameDir(t.Text) : t.Text.Trim().Trim('"');
                    if (Directory.Exists(cur)) dlg.SelectedPath = cur;
                    if (dlg.ShowDialog() == WinForms.DialogResult.OK) t.Text = dlg.SelectedPath;
                }
            };
            Grid.SetColumn(browse, isGame ? 2 : 1);
            g.Children.Add(browse);
            return g;
        }

        // Rows that depend on another setting are redrawn when it changes.
        private TextBlock _warnings;
        private TextBlock _folderCheck;

        private static readonly string[][] GameSettingMap = new[]
        {
            new[] { "desired_fps", "desired_fps" },
            new[] { "texture_streaming_quality", "texture_streaming_quality" },
            new[] { "max_tex_upgrades", "max_tex_upgrades_per_frame" },
            new[] { "rt_sun_shadows", "rt_directional_shadows" },
            new[] { "rt_local_shadows", "rt_local_shadows" },
            new[] { "rt_lod_light_shadows", "rt_lod_light_shadows" },
            new[] { "rt_dynamic_shadows", "rt_dynamic_shadows" },
            new[] { "bvh_quality", "bvh_quality" },
            new[] { "reflection_quality", "reflection_quality" },
            new[] { "gi_quality", "global_illumination_quality" },
            new[] { "volumetrics_quality", "volumetrics_quality" },
            new[] { "volumetrics_lighting", "volumetrics_lighting_quality" },
            new[] { "volumetrics_full_res", "volumetrics_raymarch_resolution_unclamped" }
        }.Concat(Opts.EngineKeys.Select(k => new[] { k, k })).ToArray();

        private static readonly string[] HighFpsDetailKeys =
        {
            "lod_scale", "small_cull", "grass", "trees", "vehicle_bias", "vehicle_hd", "particles"
        };

        private static readonly string[] RtOnlyKeys =
        {
            "rt_sun_shadows", "rt_local_shadows", "rt_lod_light_shadows", "rt_dynamic_shadows",
            "bvh_quality", "reflection_quality", "gi_quality"
        };

        private void OnChanged(string key)
        {
            bool needRefresh = _performanceChanged;
            _performanceChanged = false;
            if (key == "allow_rt")
            {
                if (Get("allow_rt") == "1") {
                    SyncGameGraphics();
                    SaveSettings();
                    needRefresh = true;
                }
                if (Get("allow_rt") == "0")
                {
                    if (Get("light_rt") == "1") { _s["light_rt"] = "0"; needRefresh = true; }
                    foreach (string rk in RtOnlyKeys)
                    {
                        if (Get(rk) != Opts.InGame) { _s[rk] = Opts.InGame; needRefresh = true; }
                    }
                    if (needRefresh) SaveSettings();
                }
            }
            else if (key == "light_rt")
            {
                bool on = Get("light_rt") == "1";
                if (on && Get("allow_rt") == "0")
                {
                    _s["allow_rt"] = "1";
                    needRefresh = true;
                }
                UpdateGameSettingsIni(on ? HighFpsGameIni : RecommendedGameIni);
                foreach (var p in on ? HighFpsGameIni : RecommendedGameIni)
                {
                    foreach (var m in GameSettingMap)
                        if (string.Equals(m[1], p[0], StringComparison.OrdinalIgnoreCase))
                            _s[m[0]] = on ? p[1] : Opts.InGame;
                }
                SaveSettings();
                needRefresh = true;
            }
            else if (key == "frame_generation")
            {
                string fg = Get("frame_generation");
                bool fgOn = fg == "2x" || fg == "3x" || fg == "4x";
                if (fgOn)
                {
                    if ((Get("upscaler") == "off" || Get("upscaler") == "game")) { _s["upscaler"] = "fsr"; needRefresh = true; }
                    if ((fg == "3x" || fg == "4x") && (Get("frame_generator") == "fsr" || Get("frame_generator") == "ditto"))
                    {
                        _s["frame_generator"] = "mvfg";
                        needRefresh = true;
                    }
                    if (needRefresh) SaveSettings();
                }
            }
            else if (key == "frame_generator")
            {
                string gen = Get("frame_generator");
                string fg = Get("frame_generation");
                if ((gen == "fsr" || gen == "ditto") && (fg == "3x" || fg == "4x"))
                {
                    _s["frame_generation"] = "2x";
                    SaveSettings();
                    needRefresh = true;
                }
            }
            else if (key == "upscaler")
            {
                if ((Get("upscaler") == "off" || Get("upscaler") == "game"))
                {
                    string fg = Get("frame_generation");
                    if (fg == "2x" || fg == "3x" || fg == "4x") { _s["frame_generation"] = "off"; needRefresh = true; }
                    string nr = Get("neural");
                    if (nr != Opts.InGame && nr != "off") { _s["neural"] = "off"; needRefresh = true; }
                    if (needRefresh) SaveSettings();
                }
            }
            else if (key == "neural")
            {
                string nr = Get("neural");
                if (nr != Opts.InGame && nr != "off")
                {
                    if ((Get("upscaler") == "off" || Get("upscaler") == "game")) { _s["upscaler"] = "fsr"; needRefresh = true; }
                    if (Get("neural_card") == "nvidia") { _s["neural_card"] = "amd"; needRefresh = true; }
                    if (needRefresh) SaveSettings();
                }
            }
            else if (key == "neural_card")
            {
                if (Get("neural_card") == "nvidia")
                {
                    string nr = Get("neural");
                    if (nr != Opts.InGame && nr != "off") { _s["neural"] = "off"; SaveSettings(); needRefresh = true; }
                }
            }
            else if (key == "high_fps_detail")
            {
                bool on = Get("high_fps_detail") == "1";
                UpdateGameSettingsIni(on ? HighFpsDetailGameIni : RecommendedDetailGameIni);
                // Keep individual launcher env overrides at Set in game so F1 can toggle live too.
                foreach (string k in HighFpsDetailKeys)
                    _s[k] = Opts.InGame;
                SaveSettings();
                needRefresh = true;
            }
            else if (Array.IndexOf(HighFpsDetailKeys, key) >= 0)
            {
                if (Get("high_fps_detail") == "1" && Get(key) != Opts.InGame)
                {
                    _s["high_fps_detail"] = "0";
                    SaveSettings();
                    needRefresh = true;
                }
            }
            else if (key == "diag_log")
            {
                if (Get("diag_log") == "0")
                {
                    if (Get("diag_frames") == "1") { _s["diag_frames"] = "0"; needRefresh = true; }
                    if (Get("cpu_profile") == "1") { _s["cpu_profile"] = "0"; needRefresh = true; }
                    if (needRefresh) SaveSettings();
                }
            }
            else if (key == "diag_frames" || key == "cpu_profile")
            {
                if (Get(key) == "1" && Get("diag_log") == "0")
                {
                    _s["diag_log"] = "1";
                    SaveSettings();
                    needRefresh = true;
                }
            }
            else
            {
                foreach (var m in GameSettingMap)
                {
                    if (string.Equals(m[0], key, StringComparison.OrdinalIgnoreCase))
                    {
                        string v = Get(key);
                        UpdateGameSettingsIni(new[] { new[] { m[1], v == Opts.InGame ? "default" : v } });
                        if (Array.IndexOf(RtOnlyKeys, key) < 0 && key != "volumetrics_quality") break;
                        if (v != Opts.InGame && Array.IndexOf(RtOnlyKeys, key) >= 0 && Get("allow_rt") == "0")
                        {
                            _s["allow_rt"] = "1";
                            SaveSettings();
                            needRefresh = true;
                        }
                        bool? lightMatch = ReadGameIniGroup(HighFpsGameIni);
                        if (lightMatch.HasValue && Get("allow_rt") != "0")
                        {
                            string want = lightMatch.Value ? "1" : "0";
                            if (Get("light_rt") != want) { _s["light_rt"] = want; SaveSettings(); needRefresh = true; }
                        }
                        break;
                    }
                }
            }
            if (key == "upscaler" || key == "frame_generation" || key == "resolution") needRefresh = true;
            if (_page == "setup" && (needRefresh || key == "console" || key == "neural" || key == "upscaler_mode")) { Redraw(); return; }
            if ((needRefresh || key == "console") && _page == "settings") { Show("settings"); return; }
            if (_warnings != null) UpdateWarnings();
            if (_folderCheck != null && key == "game_dir") UpdateFolderCheck();
        }

        // GPL-3.0 section 7(b): the attributions the included works ask to keep (CREDITS.md, NOTICE).
        private UIElement AboutBlock()
        {
            var panel = new StackPanel { Margin = new Thickness(0, 8, 0, 0) };
            panel.Children.Add(GroupHeading("About"));
            panel.Children.Add(new TextBlock
            {
                Text = Brand.Name + " " + Brand.Version + " \u2014 GPL-3.0-or-later. Based on larp (VIctory), the Xbox Series compatibility layer.\n" +
                       "Includes Atlas Package (Atlas, Mid-Layer, Loom) \u2014 GPL-3.0-or-later.\n" +
                       "See CREDITS.md and NOTICE in the install folder for the full list.",
                Foreground = Pal.Muted,
                FontSize = 12.5,
                TextWrapping = TextWrapping.Wrap,
                Margin = new Thickness(14, 0, 14, 0)
            });
            return panel;
        }

        private UIElement WarningsBlock()
        {
            _warnings = new TextBlock { Foreground = Pal.Amber, FontSize = 12.5, TextWrapping = TextWrapping.Wrap, Margin = new Thickness(14, 12, 14, 0) };
            UpdateWarnings();
            return _warnings;
        }

        private void UpdateWarnings()
        {
            string count = Get("frame_generation"), gen = Get("frame_generator"), up = Get("upscaler");
            bool fgOn = count == "2x" || count == "3x" || count == "4x";
            var lines = new List<string>();
            if ((count == "3x" || count == "4x") && (gen == "fsr" || gen == "ditto"))
                lines.Add("AMD FSR frame generation makes one frame between two real ones, so " + count + " runs as 2x. Pick the built-in generator for 3x or 4x.");
            if (fgOn && (up == "off" || up == "game"))
                lines.Add("Frame generation needs an upscaler on (AMD FSR at native is fine).");
            if (fgOn && gen == "dlss")
                lines.Add("DLSS frame generation needs an NVIDIA card; on AMD pick AMD FSR or the built-in generator.");
            string nr = Get("neural");
            if (nr != Opts.InGame && nr != "off" && (up == "off" || up == "game"))
                lines.Add("Neural rendering needs an upscaler on.");

            if (Get("allow_rt") == "0")
                lines.Add("Ray tracing is fully disabled (LARP_NO_RT=1) and Light RT is off. Because this game uses RT for global illumination and reflections, some areas may look darker.");
            if (Get("neural_card") == "nvidia")
                lines.Add("Neural rendering on NVIDIA cards is not supported yet and stays off. The normal DLSS upscaler does not need it.");
            _warnings.Text = string.Join(Environment.NewLine, lines.ToArray());
            _warnings.Visibility = lines.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        }

        private UIElement FolderCheck()
        {
            _folderCheck = new TextBlock { FontSize = 12.5, Margin = new Thickness(14, 12, 14, 0), TextWrapping = TextWrapping.Wrap };
            UpdateFolderCheck();
            return _folderCheck;
        }

        private void UpdateFolderCheck()
        {
            if (!File.Exists(_appExe))
            {
                _folderCheck.Text = "bin\\" + Brand.Exe + " is missing from " + _appDir + ".";
                _folderCheck.Foreground = Pal.Red;
            }
            else if (GameFolderOk())
            {
                string dir = NormalizeGameDir(Get("game_dir"));
                bool hasAppdata = File.Exists(System.IO.Path.Combine(dir, "appdata0.rpf"));
                bool hasTtdb = File.Exists(System.IO.Path.Combine(dir, "data", "ttdb", "graphics", "ttdb_graphics.ttpf"));
                if (hasAppdata && hasTtdb)
                {
                    _folderCheck.Text = "Found " + Brand.TitleExe + ", appdata0.rpf, and ttdb_graphics.ttpf \u2014 ready to play.";
                    _folderCheck.Foreground = Pal.Green;
                }
                else
                {
                    var miss = new List<string>();
                    if (!hasAppdata) miss.Add("appdata0.rpf");
                    if (!hasTtdb) miss.Add("data\\ttdb\\graphics\\ttdb_graphics.ttpf");
                    _folderCheck.Text = "Found " + Brand.TitleExe + ", but missing: " + string.Join(", ", miss.ToArray()) + ".";
                    _folderCheck.Foreground = Pal.Amber;
                }
            }
            else
            {
                _folderCheck.Text = "Pick " + Brand.TitleExe + " or the folder containing your game files.";
                _folderCheck.Foreground = Pal.Amber;
            }
        }

        private bool GameFolderOk()
        {
            string dir = NormalizeGameDir(Get("game_dir"));
            return dir.Length > 0 && File.Exists(System.IO.Path.Combine(dir, Brand.TitleExe)) && File.Exists(_appExe);
        }

        // ---------------------------------------------------------------- setup & presets

        private static readonly string[][] BaseSettings =
        {
            new[] { "console", "Xbox Series X" },
            new[] { "display_mode", "borderless" },
            new[] { "fps", "off" },
            new[] { "vsync", "0" },
            new[] { "hdr", "0" },
            new[] { "upscaler", "fsr" },
            new[] { "upscaler_mode", "quality" },
            new[] { "sharpening", "1" },
            new[] { "frame_generation", "2x" },
            new[] { "frame_generator", "mvfg" },
            new[] { "hudless_fg", "1" },
            new[] { "texture_detail", Opts.InGame },
            new[] { "texture_streaming_quality", "ultra" },
            new[] { "max_tex_upgrades", "5" },
            new[] { "exposure", "0.0" },
            new[] { "contrast", Opts.InGame },
            new[] { "saturation", Opts.InGame },
            new[] { "allow_rt", "1" },
            new[] { "light_rt", "0" },
            new[] { "neural", "off" },
            new[] { "pipeline_mode", "compile-all" },
            new[] { "preload_threads", "high" },
            new[] { "pipeline_wait", "0" },
            new[] { "stream_budget", "default" },
            new[] { "high_fps_detail", "0" },
            new[] { "lod_scale", Opts.InGame },
            new[] { "small_cull", Opts.InGame },
            new[] { "grass", Opts.InGame },
            new[] { "trees", Opts.InGame },
            new[] { "vehicle_bias", Opts.InGame },
            new[] { "vehicle_hd", Opts.InGame },
            new[] { "particles", Opts.InGame }
        };

        private static readonly string[][] NoScaling = BaseSettings.Select(pair =>
            new[] { pair[0], pair[0] == "upscaler" || pair[0] == "frame_generation" ? "off" :
                pair[0] == "hudless_fg" ? "0" : pair[0] == "upscaler_mode" ? "native" : pair[1] }).Concat(new[] { new[] { "title_taa", "off" } }).ToArray();

        // Keep display, controls and shader preparation choices. Clear saved
        // graphics overrides as well as launcher flags from earlier presets.
        private static string[][] GameProfile(bool native)
        {
            var pairs = new List<string[]>();
            pairs.Add(new[] { "upscaler_mode", native ? "balanced" : Opts.InGame });
            foreach (string key in "sharpening texture_detail exposure contrast saturation frame_generator neural_style neural_strength neural_preset neural_sync neural_follow lod_scale small_cull grass trees vehicle_bias vehicle_hd vehicle_tex particles".Split(' '))
                pairs.Add(new[] { key, native && key == "sharpening" ? "1" : native && key == "frame_generator" ? "mvfg" : Opts.InGame });
            foreach (var m in GameSettingMap) pairs.Add(new[] { m[0],
                m[0] == "texture_streaming_quality" ? "ultra" :
                m[0] == "max_tex_upgrades" ? "5" :
                m[0] == "vrs_enabled" ? "on" :
                m[0] == "ssro_sample_count" ? "2" : Opts.InGame });
            pairs.AddRange(new[] {
                new[] { "upscaler", native ? "optiscaler" : "game" }, new[] { "hudless_fg", native ? "1" : "0" },
                new[] { "frame_generation", native ? "3x" : "off" }, new[] { "neural", "off" },
                new[] { "allow_rt", "1" }, new[] { "light_rt", "0" },
                new[] { "high_fps_detail", "0" }, new[] { "stream_budget", "default" }
            });
            return pairs.ToArray();
        }

        private string[][] GameGraphicsDefaults(bool native)
        {
            var keys = new HashSet<string>(("upscaler upscaler_mode upscaler_sharpening exposure frame_generation frame_generator neural_rendering neural_sync neural_style neural_strength neural_preset neural_follow_motion texture_detail texture_streaming_quality max_tex_upgrades_per_frame scaling_mode motion_blur motion_blur_limit motion_blur_scale gamma directional_shadow_quality desired_fps vehicle_max_texture_quality").Split(' '), StringComparer.OrdinalIgnoreCase);
            foreach (var m in GameSettingMap) keys.Add(m[1]);
            foreach (var m in RecommendedDetailGameIni) keys.Add(m[0]);
            string file = System.IO.Path.Combine(_appDir, "data", "7952987A", "settings.ini");
            if (File.Exists(file))
            {
                bool quality = false;
                foreach (string raw in File.ReadAllLines(file))
                {
                    string line = raw.Trim();
                    if (line.StartsWith("[")) quality = line.Equals("[untested]", StringComparison.OrdinalIgnoreCase);
                    if (quality && Regex.IsMatch(line, @"^[a-zA-Z0-9_]+\s*=")) keys.Add(line.Split('=')[0].Trim());
                }
            }
            return keys.Select(k => new[] { k,
                k == "texture_streaming_quality" ? "ultra" :
                k == "max_tex_upgrades_per_frame" ? "5" :
                k == "vrs_enabled" ? "on" :
                k == "ssro_sample_count" ? "2" :
                k == "upscaler" ? (native ? "fsr" : "off") :
                k == "frame_generation" ? (native ? "3x" : "off") :
                k == "frame_generator" ? (native ? "mvfg" : "default") :
                native && k == "upscaler_mode" ? "balanced" : native && k == "upscaler_sharpening" ? "1" : "default" }).ToArray();
        }

        private bool GameApplied(bool native)
        {
            return IsPresetApplied(GameProfile(native)) &&
                (!File.Exists(System.IO.Path.Combine(_appDir, "data", "7952987A", "settings.ini")) ||
                 ReadGameIniGroup(GameGraphicsDefaults(native)) == true);
        }

        private void ApplyGameProfile(bool native)
        {
            if (_running != null) { Message("Close the game before restoring graphics defaults."); return; }
            var defaults = GameGraphicsDefaults(native);
            UpdateGameSettingsIni(defaults);
            if (ReadGameIniGroup(defaults) != true) { Message("Could not save game graphics defaults. Check access to settings.ini."); return; }
            ApplyPreset(GameProfile(native), null);
        }

        private void ApplyNoScaling()
        {
            if (_running != null) { Message("Close the game before applying native settings."); return; }
            var defaults = RecommendedDetailGameIni.Concat(RecommendedGameIni).Concat(new[] {
                new[] { "texture_streaming_quality", "ultra" },
                new[] { "upscaler", "off" }, new[] { "upscaler_mode", "native" },
                new[] { "frame_generation", "off" }, new[] { "frame_generator", "default" }
            }).ToArray();
            UpdateGameSettingsIni(defaults);
            if (ReadGameIniGroup(defaults) != true) { Message("Could not save native settings. Check access to settings.ini."); return; }
            SyncGameGraphics();
            ApplyPreset(NoScaling, null);
        }

        private static readonly string[][] HighFps =
        {
            new[] { "console", "Xbox Series X" },
            new[] { "display_mode", "borderless" },
            new[] { "fps", "off" },
            new[] { "vsync", "0" },
            new[] { "hdr", "0" },
            new[] { "upscaler", "fsr" },
            new[] { "upscaler_mode", "quality" },
            new[] { "sharpening", "1" },
            new[] { "frame_generation", "2x" },
            new[] { "frame_generator", "mvfg" },
            new[] { "hudless_fg", "1" },
            new[] { "texture_detail", Opts.InGame },
            new[] { "texture_streaming_quality", "ultra" },
            new[] { "max_tex_upgrades", "5" },
            new[] { "exposure", "0.0" },
            new[] { "contrast", Opts.InGame },
            new[] { "saturation", Opts.InGame },
            new[] { "allow_rt", "1" },
            new[] { "light_rt", "1" },
            new[] { "neural", "off" },
            new[] { "pipeline_mode", "compile-all" },
            new[] { "preload_threads", "high" },
            new[] { "pipeline_wait", "0" },
            new[] { "stream_budget", "default" },
            new[] { "high_fps_detail", "1" },
            new[] { "lod_scale", Opts.InGame },
            new[] { "small_cull", Opts.InGame },
            new[] { "grass", Opts.InGame },
            new[] { "trees", Opts.InGame },
            new[] { "vehicle_bias", Opts.InGame },
            new[] { "vehicle_hd", Opts.InGame },
            new[] { "particles", Opts.InGame }
        };

        private static readonly string[][] TinkerInGame =
        {
            new[] { "console", "Xbox Series X" },
            new[] { "display_mode", "borderless" },
            new[] { "fps", "off" },
            new[] { "vsync", "0" },
            new[] { "hdr", "0" },
            new[] { "upscaler", Opts.InGame },
            new[] { "upscaler_mode", Opts.InGame },
            new[] { "sharpening", Opts.InGame },
            new[] { "frame_generation", Opts.InGame },
            new[] { "frame_generator", Opts.InGame },
            new[] { "hudless_fg", "1" },
            new[] { "texture_detail", Opts.InGame },
            new[] { "texture_streaming_quality", "ultra" },
            new[] { "exposure", Opts.InGame },
            new[] { "neural", Opts.InGame },
            new[] { "pipeline_mode", "compile-all" },
            new[] { "preload_threads", "high" },
            new[] { "pipeline_wait", "0" },
            new[] { "stream_budget", "default" },
            new[] { "lod_scale", Opts.InGame },
            new[] { "small_cull", Opts.InGame },
            new[] { "grass", Opts.InGame },
            new[] { "trees", Opts.InGame },
            new[] { "vehicle_bias", Opts.InGame },
            new[] { "vehicle_hd", Opts.InGame },
            new[] { "particles", Opts.InGame }
        };

        private static readonly string[][] RecommendedGameIni =
        {
            new[] { "directional_shadow_quality", "default" },
            new[] { "reflection_quality", "default" },
            new[] { "rt_local_shadows", "default" },
            new[] { "rt_lod_light_shadows", "default" },
            new[] { "rt_dynamic_shadows", "default" },
            new[] { "volumetrics_quality", "default" }
        };

        private static readonly string[][] HighFpsGameIni =
        {
            new[] { "reflection_quality", "low" },
            new[] { "rt_local_shadows", "low" },
            new[] { "rt_lod_light_shadows", "off" },
            new[] { "rt_dynamic_shadows", "off" },
            new[] { "volumetrics_quality", "low" }
        };

        private static readonly string[][] RecommendedDetailGameIni =
        {
            new[] { "lod_scale", "default" },
            new[] { "small_cull_threshold", "default" },
            new[] { "grass_lod", "default" },
            new[] { "tree_quality", "default" },
            new[] { "vehicle_lod_bias", "default" },
            new[] { "vehicle_hd_count", "default" },
            new[] { "particle_quality", "default" }
        };

        private static readonly string[][] HighFpsDetailGameIni =
        {
            new[] { "lod_scale", "0.85" },
            new[] { "small_cull_threshold", "1.35" },
            new[] { "grass_lod", "0.75" },
            new[] { "tree_quality", "medium" },
            new[] { "vehicle_lod_bias", "0.5" },
            new[] { "vehicle_hd_count", "1" },
            new[] { "particle_quality", "medium" }
        };

        // The 2.1 profile. Resolution, personal controls, paths and audio stay local.
        private static readonly string[][] InitialSettings = BuildRecommended();

        private static string[][] BuildRecommended()
        {
            var profile = BaseSettings.ToDictionary(p => p[0], p => p[1]);
            foreach (var p in GameProfile(true)) profile[p[0]] = p[1];
            foreach (var p in HighFpsGameIni) profile[p[0]] = p[1];
            profile["upscaler"] = "fsr";
            profile["upscaler_mode"] = "native";
            profile["sharpening"] = "1";
            profile["frame_generation"] = "off";
            profile["hudless_fg"] = "0";
            profile["frame_generator"] = "mvfg";
            profile["desired_fps"] = "60";
            profile["texture_streaming_quality"] = "ultra";
            profile["max_tex_upgrades"] = "5";
            profile["vrs_enabled"] = "on";
            profile["ssro_sample_count"] = "2";
            profile["light_rt"] = "1";
            profile["neural_card"] = "amd";
            profile["chunks_max"] = "8000";
            foreach (var key in "native_f16 tex_atlas shader_loop_exit shader_join_edges".Split(' ')) profile[key] = "auto";
            foreach (var key in ("chunks chunks_active chunks_release tex_links midlayer_budget vram_line shader_d2 " +
                "compute_chain barrier_coalesce " +
                "chunks_atlas one_queue diag_log diag_frames cpu_profile").Split(' ')) profile[key] = "0";
            foreach (var key in ("chunks_lead fixed_state_cache host_ia_cache delta_root_constants empty_work_skip entry_cache " +
                "upload_pool wddm_batch dma_copy_coalesce deep_barriers copy_batch_barriers kestrel_rt_sites larp_texture_at_cache " +
                "larp_copy_memo larp_descriptor_stripes smart_split fast_permute " +
                "opt_barrier_dedup opt_draw_fast opt_gpu_upload_staging compute_chain_tex sync_after_compute narrow_indirect scoped_copy_barrier rt_narrow_barriers rt_parallel_blas").Split(' ')) profile[key] = "1";
            return profile.Select(p => new[] { p.Key, p.Value }).ToArray();
        }

        private string[][] RecommendedGraphics()
        {
            var game = GameGraphicsDefaults(true).ToDictionary(p => p[0], p => p[1]);
            foreach (var p in HighFpsGameIni) game[p[0]] = p[1];
            game["desired_fps"] = "60";
            game["texture_streaming_quality"] = "ultra";
            game["max_tex_upgrades_per_frame"] = "5";
            game["vrs_enabled"] = "on";
            game["ssro_sample_count"] = "2";
            game["directional_shadow_quality"] = "low";
            game["upscaler"] = "fsr";
            game["upscaler_mode"] = "native"; game["upscaler_sharpening"] = "default";
            game["frame_generation"] = "off";
            game["frame_generator"] = "mvfg";
            return game.Select(p => new[] { p.Key, p.Value }).ToArray();
        }

        private bool RecommendedApplied()
        {
            var game = ReadGameValues();
            if (game == null) return false;
            foreach (var p in InitialSettings) {
                // Older profiles delegate the multiplier to settings.ini.
                if (p[0] == "frame_generation" && Get(p[0]) == Opts.InGame) continue;
                if (!String.Equals(Get(p[0]), p[1], StringComparison.OrdinalIgnoreCase)) return false;
            }
            foreach (var p in RecommendedGraphics()) {
                // Explicit launcher overrides win over stale game-file scale and FG values.
                if (p[0] == "upscaler_mode" || (p[0] == "frame_generation" && Get(p[0]) == "off")) continue;
                string value;
                if (!game.TryGetValue(p[0], out value)) value = "default";
                if (!String.Equals(value, p[1], StringComparison.OrdinalIgnoreCase)) return false;
            }
            return true;
        }

        private void ApplyRecommended()
        {
            if (_running != null) { Message("Close the game before applying Recommended."); return; }
            var graphics = RecommendedGraphics();
            UpdateGameSettingsIni(graphics);
            if (ReadGameIniGroup(graphics) != true) { Message("Could not save Recommended. Check access to settings.ini."); return; }
            ApplyPreset(InitialSettings, null);
        }

        private void InitializeRecommended()
        {
            if (File.Exists(_settingsIni) || ReadGameValues() != null) return;
            ApplyRecommended();
        }

        private readonly Dictionary<string,string> _defaultsX = new Dictionary<string,string>();
        private readonly Dictionary<string,string> _defaultsS = new Dictionary<string,string>();

        private void LoadGraphicsDefaults()
        {
            _defaultsX.Clear();
            _defaultsS.Clear();
            // Values observed before overrides on the Series X profile.
            _defaultsX["reflection_quality"] = "low";
            _defaultsX["rt_local_shadows"] = "low";
            _defaultsX["rt_lod_light_shadows"] = "off";
            _defaultsX["rt_dynamic_shadows"] = "on";
            _defaultsX["volumetrics_quality"] = "4";
            foreach (string profile in new[] { "x", "s" })
            {
                var defaults = profile == "x" ? _defaultsX : _defaultsS;
                string path = System.IO.Path.Combine(_appDir, "data", "7952987A", "graphics-defaults-" + profile + ".ini");
                try
                {
                    if (!File.Exists(path)) continue;
                    foreach (string line in File.ReadLines(path))
                    {
                        var pair = line.Split(new[] { '=' }, 2);
                        if (pair.Length == 2 && Regex.IsMatch(pair[1], @"^[a-zA-Z0-9+./ -]{1,24}$"))
                            defaults[pair[0]] = pair[1];
                    }
                }
                catch (IOException) { }
                catch (UnauthorizedAccessException) { }
            }
        }

        private string TitleDefault(string key)
        {
            var defaults = Get("console") == "Xbox Series S" ? _defaultsS : _defaultsX;
            string field = null;
            foreach (var m in GameSettingMap) if (key == m[0]) field = m[1];
            if (field == null) return null;
            string v;
            if (!defaults.TryGetValue(field, out v)) return "";
            return char.ToUpperInvariant(v[0]) + v.Substring(1);
        }

        private string DisplayChoiceLabel(Opt o, Choice c)
        {
            if (c.Value == Opts.InGame)
            {
                if (o.Key == "desired_fps") return "Off";
                string value = TitleDefault(o.Key);
                if (o.Key == "upscaler") return "Auto (DLSS or FSR)";
                if (value != null)
                    return value.Length == 0 ? "Game default" : "Default (" + value + ")";
                return c.Label;
            }
            if (o.Key != "upscaler_mode") return c.Label;
            string scaleStr = UpscalerScaleValue(c.Value);
            double scale;
            if (!double.TryParse(scaleStr, System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out scale) || scale <= 0)
                return c.Label;
            int outW = 0, outH = 0;
            string res = Get("resolution");
            int x = res.IndexOf('x');
            if (x > 0)
            {
                int.TryParse(res.Substring(0, x).Trim(), out outW);
                int.TryParse(res.Substring(x + 1).Trim(), out outH);
            }
            if (outW <= 0 || outH <= 0)
            {
                bool seriesS = string.Equals(Get("console"), "Xbox Series S", StringComparison.OrdinalIgnoreCase);
                outW = seriesS ? 1920 : 3840;
                outH = seriesS ? 1080 : 2160;
            }
            int rw = ((int)Math.Round(outW * scale) + 1) & ~1;
            int rh = ((int)Math.Round(outH * scale) + 1) & ~1;
            return c.Label + " (" + rw + "x" + rh + ")";
        }

        private bool IsPresetApplied(string[][] preset)
        {
            foreach (var pair in preset)
                if (!string.Equals(Get(pair[0]), pair[1], StringComparison.OrdinalIgnoreCase)) return false;
            return true;
        }

        private bool IsHighFpsApplied() { return IsPresetApplied(HighFps); }
        private bool IsTinkerInGameApplied() { return IsPresetApplied(TinkerInGame); }

        private void UpdateGameSettingsIni(string[][] pairs)
        {
            try
            {
                string dir = System.IO.Path.Combine(_appDir, "data", "7952987A");
                string path = System.IO.Path.Combine(dir, "settings.ini");
                Directory.CreateDirectory(dir);
                var map = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
                foreach (var p in pairs) map[p[0]] = p[1];
                var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                var lines = File.Exists(path) ? new List<string>(File.ReadAllLines(path)) : new List<string>();
                for (int i = 0; i < lines.Count; i++)
                {
                    string trim = lines[i].Trim();
                    if (trim.Length == 0 || trim.StartsWith(";") || trim.StartsWith("#") || trim.StartsWith("[")) continue;
                    int eq = trim.IndexOf('=');
                    if (eq <= 0) continue;
                    string k = trim.Substring(0, eq).Trim();
                    string newVal;
                    if (map.TryGetValue(k, out newVal))
                    {
                        lines[i] = k + " = " + newVal;
                        seen.Add(k);
                    }
                }
                foreach (var p in pairs)
                {
                    if (!seen.Contains(p[0]))
                        lines.Add(p[0] + " = " + p[1]);
                }
                File.WriteAllLines(path, lines.ToArray(), new UTF8Encoding(false));
            }
            catch { }
        }

        private void ApplyPreset(string[][] preset, string[][] gameIni)
        {
            foreach (var pair in preset) _s[pair[0]] = pair[1];
            PerformanceRules.Resolve(_s, null);
            SaveSettings();
            if (gameIni != null) {
                UpdateGameSettingsIni(gameIni);
                SyncGameGraphics();
                SaveSettings();
            }
            if (_page == "setup") Redraw();
            else if (_page == "settings") Show("settings");
        }

        private void ApplyHighFps()
        {
            UpdateGameSettingsIni(HighFpsDetailGameIni);
            ApplyPreset(HighFps, HighFpsGameIni);
        }
        private void ApplyTinkerInGame() { ApplyPreset(TinkerInGame, null); }

        private string PresetsDir() { return System.IO.Path.Combine(_appDir, "presets"); }

        private static string SanitizePresetName(string raw)
        {
            if (string.IsNullOrWhiteSpace(raw)) return "";
            var sb = new StringBuilder();
            char[] bad = System.IO.Path.GetInvalidFileNameChars();
            foreach (char ch in raw.Trim())
            {
                if (Array.IndexOf(bad, ch) < 0 && ch != '.' && ch != '[' && ch != ']')
                    sb.Append(ch);
            }
            string s = sb.ToString().Trim();
            if (s.Length > 40) s = s.Substring(0, 40).Trim();
            return s;
        }

        private List<string> ListCustomPresets()
        {
            var names = new List<string>();
            try
            {
                string dir = PresetsDir();
                if (!Directory.Exists(dir)) return names;
                foreach (string f in Directory.GetFiles(dir, "*.ini"))
                {
                    string n = System.IO.Path.GetFileNameWithoutExtension(f);
                    if (!string.IsNullOrWhiteSpace(n)) names.Add(n);
                }
                names.Sort(StringComparer.OrdinalIgnoreCase);
            }
            catch { }
            return names;
        }

        private bool IsCustomPresetActive(string name)
        {
            try
            {
                string path = System.IO.Path.Combine(PresetsDir(), name + ".ini");
                if (!File.Exists(path)) return false;
                string section = "launcher";
                int checkedCount = 0;
                foreach (string raw in File.ReadAllLines(path))
                {
                    string line = raw.Trim();
                    if (line.Length == 0 || line.StartsWith(";") || line.StartsWith("#")) continue;
                    if (line.StartsWith("[") && line.EndsWith("]"))
                    {
                        section = line.Substring(1, line.Length - 2).Trim().ToLowerInvariant();
                        continue;
                    }
                    if (section != "launcher") continue;
                    int eq = line.IndexOf('=');
                    if (eq <= 0) continue;
                    string k = line.Substring(0, eq).Trim().ToLowerInvariant();
                    string v = line.Substring(eq + 1).Trim();
                    if (k == "hor_plus" || k == "game_dir" || k == "setup_done") continue;
                    if (!string.Equals(Get(k), v, StringComparison.OrdinalIgnoreCase)) return false;
                    checkedCount++;
                }
                return checkedCount > 0;
            }
            catch { return false; }
        }

        private void SaveCustomPreset(string rawName)
        {
            string name = SanitizePresetName(rawName);
            if (name.Length == 0)
            {
                Message("Enter a preset name first (letters, numbers, spaces, - or _).");
                return;
            }
            try
            {
                string dir = PresetsDir();
                Directory.CreateDirectory(dir);
                string path = System.IO.Path.Combine(dir, name + ".ini");
                var sb = new StringBuilder();
                sb.AppendLine("; Custom Kestrel preset: " + name);
                sb.AppendLine("[launcher]");
                foreach (var kv in Opts.ByKey)
                {
                    if (kv.Key == "game_dir" || kv.Key == "setup_done") continue;
                    sb.AppendLine(kv.Key + " = " + Get(kv.Key));
                }
                string gameIni = System.IO.Path.Combine(_appDir, "data", "7952987A", "settings.ini");
                if (File.Exists(gameIni))
                {
                    sb.AppendLine();
                    sb.AppendLine("[game]");
                    foreach (string raw in File.ReadAllLines(gameIni))
                    {
                        string line = raw.Trim();
                        if (line.Length == 0 || line.StartsWith(";") || line.StartsWith("#") || line.StartsWith("[")) continue;
                        if (line.IndexOf('=') > 0) sb.AppendLine(line);
                    }
                }
                File.WriteAllText(path, sb.ToString(), new UTF8Encoding(false));
                if (_page == "settings") Show("settings");
                else if (_page == "setup") Redraw();
            }
            catch (Exception ex)
            {
                Message("Could not save preset \"" + name + "\":\n\n" + ex.Message);
            }
        }

        private void LoadCustomPreset(string name)
        {
            try
            {
                string path = System.IO.Path.Combine(PresetsDir(), name + ".ini");
                if (!File.Exists(path)) return;
                var launcherPairs = new List<string[]>();
                var gamePairs = new List<string[]>();
                string section = "launcher";
                foreach (string raw in File.ReadAllLines(path))
                {
                    string line = raw.Trim();
                    if (line.Length == 0 || line.StartsWith(";") || line.StartsWith("#")) continue;
                    if (line.StartsWith("[") && line.EndsWith("]"))
                    {
                        section = line.Substring(1, line.Length - 2).Trim().ToLowerInvariant();
                        continue;
                    }
                    int eq = line.IndexOf('=');
                    if (eq <= 0) continue;
                    string k = line.Substring(0, eq).Trim().ToLowerInvariant();
                    string v = line.Substring(eq + 1).Trim();
                    if (section == "launcher")
                    {
                        if (k == "hor_plus" || k == "game_dir" || k == "setup_done") continue;
                        Opt o;
                        string norm = Opts.ByKey.TryGetValue(k, out o) ? Normalize(o, v) : v;
                        launcherPairs.Add(new[] { k, norm });
                    }
                    else if (section == "game")
                    {
                        gamePairs.Add(new[] { k, v });
                    }
                }
                ApplyPreset(launcherPairs.ToArray(), gamePairs.Count > 0 ? gamePairs.ToArray() : null);
            }
            catch (Exception ex)
            {
                Message("Could not load preset \"" + name + "\":\n\n" + ex.Message);
            }
        }

        private void DeleteCustomPreset(string name)
        {
            var r = MessageBox.Show(this, "Delete saved preset \"" + name + "\"?", Brand.Name, MessageBoxButton.YesNo, MessageBoxImage.Question);
            if (r != MessageBoxResult.Yes) return;
            try
            {
                string path = System.IO.Path.Combine(PresetsDir(), name + ".ini");
                if (File.Exists(path)) File.Delete(path);
                if (_page == "settings") Show("settings");
                else if (_page == "setup") Redraw();
            }
            catch { }
        }

        private Border CustomPresetChip(string name, bool active)
        {
            var row = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
            var lbl = new TextBlock
            {
                Text = name,
                FontFamily = Pal.Semi,
                FontSize = 12,
                Foreground = active ? Pal.Green : Pal.Text,
                VerticalAlignment = VerticalAlignment.Center,
                Cursor = Cursors.Hand
            };
            lbl.MouseLeftButtonUp += delegate { LoadCustomPreset(name); };
            row.Children.Add(lbl);

            var del = new TextBlock
            {
                Text = "  \u00D7",
                FontFamily = Pal.Semi,
                FontSize = 13,
                Foreground = Pal.Muted,
                VerticalAlignment = VerticalAlignment.Center,
                Cursor = Cursors.Hand,
                ToolTip = "Delete preset"
            };
            del.MouseEnter += delegate { del.Foreground = Pal.Red; };
            del.MouseLeave += delegate { del.Foreground = Pal.Muted; };
            del.MouseLeftButtonUp += delegate(object s, MouseButtonEventArgs e) { e.Handled = true; DeleteCustomPreset(name); };
            row.Children.Add(del);

            var b = new Border
            {
                CornerRadius = new CornerRadius(10),
                Height = 28,
                Padding = new Thickness(10, 0, 8, 0),
                Margin = new Thickness(0, 6, 8, 0),
                Background = Pal.Input,
                BorderBrush = active ? Pal.Green : Pal.Line,
                BorderThickness = new Thickness(1),
                Child = row
            };
            b.MouseEnter += delegate { if (!active) b.BorderBrush = Pal.Dim; };
            b.MouseLeave += delegate { b.BorderBrush = active ? Pal.Green : Pal.Line; };
            return b;
        }

        private UIElement PresetSwitcherBar(bool easy = false)
        {
            bool recommended = RecommendedApplied();
            bool gameOn = GameApplied(false), gameNative = GameApplied(true);
            bool nativeOn = !gameNative && IsPresetApplied(NoScaling);
            bool fpsOn = IsHighFpsApplied();
            bool tinkerOn = IsTinkerInGameApplied();
            var customNames = ListCustomPresets();
            string activeCustom = null;
            foreach (string cn in customNames)
                if (IsCustomPresetActive(cn)) { activeCustom = cn; break; }

            var outer = new StackPanel { Margin = new Thickness(14, 2, 10, 2) };

            var g = new Grid();
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            var left = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0, 0, 14, 0) };
            left.Children.Add(new TextBlock
            {
                Text = "Quick presets",
                FontFamily = Pal.Semi,
                FontSize = 13.5,
                Foreground = Pal.Text
            });
            left.Children.Add(new TextBlock
            {
                Text = recommended ? "Recommended active. FSR Native · FG Off · lighter shadows." : gameNative ? "Kestrel Preset active. OptiScaler Balanced · Sharpening 1 · FG 3x (Built-in)." :
                    gameOn ? "Game graphics at 67% scale with frame generation off." :
                    nativeOn ? "Full resolution. Frame generation disabled." : activeCustom != null
                    ? "Saved preset \"" + activeCustom + "\" active."
                    : (tinkerOn
                        ? "Tinker in-game active (all in-game F10 graphics & draw settings unlocked as Set in game, FPS cap Off, Compile all)."
                        : (fpsOn
                            ? "High FPS active (FPS cap Off, FSR Quality, Frame Gen 2x, lower RT shadows & draw calls, Compile all)."
                                : "Custom settings active.")),
                FontSize = 11.5,
                Foreground = recommended || gameOn || gameNative || nativeOn || activeCustom != null || tinkerOn || fpsOn ? Pal.Green : Pal.Muted,
                TextWrapping = TextWrapping.Wrap,
                Margin = new Thickness(0, 2, 0, 0)
            });
            g.Children.Add(left);

            var btns = new WrapPanel { Width = 530, VerticalAlignment = VerticalAlignment.Center };
            btns.Children.Add(PresetPill("Recommended", recommended, delegate { ApplyRecommended(); }));
            btns.Children.Add(PresetPill("Kestrel Preset", gameNative, delegate { ApplyGameProfile(true); }));
            btns.Children.Add(PresetPill("High FPS", fpsOn, delegate { ApplyHighFps(); }));
            btns.Children.Add(PresetPill("Game Default", gameOn, delegate { ApplyGameProfile(false); }));
            btns.Children.Add(PresetPill("Tinker in-game", tinkerOn, delegate { ApplyTinkerInGame(); }));
            btns.Children.Add(PresetPill("No FG / No upscaling", nativeOn, delegate { ApplyNoScaling(); }));
            foreach (FrameworkElement button in btns.Children) button.Margin = new Thickness(0, 3, 8, 3);
            Grid.SetColumn(btns, 1);
            g.Children.Add(btns);
            outer.Children.Add(g);

            outer.Children.Add(new TextBlock {
                Text = "Pick a preset, then adjust resolution, frame generation and upscaling to taste.\nKestrel Preset uses OptiScaler Balanced with sharpening 1 and 3x frame generation (built-in). Choose Native under Upscaler quality for full resolution.",
                TextWrapping = TextWrapping.Wrap, Foreground = Pal.Text, FontSize = 12.5, Margin = new Thickness(0, 6, 6, 0)
            });
            outer.Children.Add(new TextBlock {
                Text = "Game TAA is optional with Upscaler Off or Game preset. FSR Native uses its own anti-aliasing.",
                TextWrapping = TextWrapping.Wrap, Foreground = Pal.Muted, FontSize = 12, Margin = new Thickness(0, 4, 6, 0)
            });
            if (!easy) AddPresetSaveControls(outer, customNames, activeCustom);
            return new Border {
                CornerRadius = new CornerRadius(12), Background = Pal.Panel,
                BorderBrush = Pal.Line, BorderThickness = new Thickness(1),
                Padding = new Thickness(4, 8, 4, 10), Margin = new Thickness(0, 0, 0, 8), Child = outer
            };
        }

        private void AddPresetSaveControls(StackPanel outer, IList<string> customNames, string activeCustom)
        {
            // Save-your-own preset bar (stored in presets\<name>.ini)
            var saveRow = new Grid { Margin = new Thickness(0, 10, 0, 0) };
            saveRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            saveRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            var nameBox = new TextBox
            {
                Height = 30,
                Background = Pal.Input,
                Foreground = Pal.Text,
                CaretBrush = Pal.Text,
                BorderBrush = Pal.Line,
                BorderThickness = new Thickness(1),
                Padding = new Thickness(10, 5, 10, 0),
                FontSize = 12.5,
                VerticalContentAlignment = VerticalAlignment.Center
            };
            var hint = new TextBlock
            {
                Text = "Save current settings as a custom preset (e.g. My 4K, Chill 60fps)...",
                FontSize = 12,
                Foreground = Pal.Muted,
                Margin = new Thickness(11, 0, 0, 0),
                VerticalAlignment = VerticalAlignment.Center,
                IsHitTestVisible = false
            };
            nameBox.TextChanged += delegate { hint.Visibility = nameBox.Text.Length == 0 ? Visibility.Visible : Visibility.Collapsed; };
            nameBox.KeyDown += (s, e) => { if (e.Key == Key.Enter) { SaveCustomPreset(nameBox.Text); e.Handled = true; } };
            var inputWrap = new Grid { Margin = new Thickness(0, 0, 8, 0) };
            inputWrap.Children.Add(nameBox);
            inputWrap.Children.Add(hint);
            saveRow.Children.Add(inputWrap);

            var saveBtn = new Border
            {
                CornerRadius = new CornerRadius(10),
                Height = 30,
                Padding = new Thickness(14, 0, 14, 0),
                Background = Pal.Input,
                BorderBrush = Pal.Dim,
                BorderThickness = new Thickness(1),
                Cursor = Cursors.Hand,
                Child = new TextBlock { Text = "Save preset", FontFamily = Pal.Semi, FontSize = 12, Foreground = Pal.Text, VerticalAlignment = VerticalAlignment.Center }
            };
            saveBtn.MouseEnter += delegate { saveBtn.Background = Pal.RowHover; saveBtn.BorderBrush = Pal.Text; };
            saveBtn.MouseLeave += delegate { saveBtn.Background = Pal.Input; saveBtn.BorderBrush = Pal.Dim; };
            saveBtn.MouseLeftButtonUp += delegate { SaveCustomPreset(nameBox.Text); };
            Grid.SetColumn(saveBtn, 1);
            saveRow.Children.Add(saveBtn);
            outer.Children.Add(saveRow);

            if (customNames.Count > 0)
            {
                var chips = new WrapPanel { Margin = new Thickness(0, 4, 0, 0) };
                foreach (string cn in customNames)
                    chips.Children.Add(CustomPresetChip(cn, string.Equals(cn, activeCustom, StringComparison.OrdinalIgnoreCase)));
                outer.Children.Add(chips);
            }

        }

        // ---------------------------------------------------------------- savefile transfer

        private string SavesDir() { return System.IO.Path.Combine(_appDir, "data", "7952987A", "saves"); }

        private static string StandaloneLarpSavesDir()
        {
            string local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
            return System.IO.Path.Combine(local, "larp", "7952987A", "saves");
        }

        private string CurrentSavesSummary()
        {
            string dir = SavesDir();
            if (!Directory.Exists(dir)) return "No savefiles in this install yet.";
            try
            {
                int files = Directory.GetFiles(dir, "*", SearchOption.AllDirectories).Length;
                if (files == 0) return "Saves folder exists, but it is empty.";
                int profiles = Directory.GetDirectories(dir).Length;
                return "Current saves: " + files + " file(s)" + (profiles > 0 ? " across " + profiles + " profile folder(s)" : "") + " in data\\7952987A\\saves.";
            }
            catch { return "Saves folder: data\\7952987A\\saves."; }
        }

        private static string ResolveSourceSavesDir(string picked, out string siblingSettingsIni)
        {
            siblingSettingsIni = null;
            if (string.IsNullOrWhiteSpace(picked) || !Directory.Exists(picked)) return null;
            string p = picked.TrimEnd('\\', '/');
            // 1. User picked an old launcher root folder (<old>\data\7952987A\saves)
            string c1 = System.IO.Path.Combine(p, "data", "7952987A", "saves");
            if (Directory.Exists(c1))
            {
                string ini = System.IO.Path.Combine(p, "data", "7952987A", "settings.ini");
                if (File.Exists(ini)) siblingSettingsIni = ini;
                return c1;
            }
            // 2. User picked the data folder (<old>\data -> 7952987A\saves)
            string c2 = System.IO.Path.Combine(p, "7952987A", "saves");
            if (Directory.Exists(c2))
            {
                string ini = System.IO.Path.Combine(p, "7952987A", "settings.ini");
                if (File.Exists(ini)) siblingSettingsIni = ini;
                return c2;
            }
            // 3. User picked the 7952987A folder directly
            string c3 = System.IO.Path.Combine(p, "saves");
            if (Directory.Exists(c3))
            {
                string ini = System.IO.Path.Combine(p, "settings.ini");
                if (File.Exists(ini)) siblingSettingsIni = ini;
                return c3;
            }
            // 4. User picked the saves folder itself (check parent for settings.ini)
            string leaf = System.IO.Path.GetFileName(p);
            if (string.Equals(leaf, "saves", StringComparison.OrdinalIgnoreCase))
            {
                string parent = System.IO.Path.GetDirectoryName(p);
                if (!string.IsNullOrEmpty(parent))
                {
                    string ini = System.IO.Path.Combine(parent, "settings.ini");
                    if (File.Exists(ini)) siblingSettingsIni = ini;
                }
                return p;
            }
            // 5. User picked a profile subfolder directly (e.g. 0009000000000001 inside saves)
            string parentDir = System.IO.Path.GetDirectoryName(p);
            if (!string.IsNullOrEmpty(parentDir) && string.Equals(System.IO.Path.GetFileName(parentDir), "saves", StringComparison.OrdinalIgnoreCase))
                return parentDir;
            return null;
        }

        private static void CopyDirectoryRecursive(string srcDir, string dstDir)
        {
            Directory.CreateDirectory(dstDir);
            foreach (string file in Directory.GetFiles(srcDir))
                File.Copy(file, System.IO.Path.Combine(dstDir, System.IO.Path.GetFileName(file)), true);
            foreach (string sub in Directory.GetDirectories(srcDir))
                CopyDirectoryRecursive(sub, System.IO.Path.Combine(dstDir, System.IO.Path.GetFileName(sub)));
        }

        private void ImportSavesFromFolder(string picked)
        {
            if (IsEngineRunning())
            {
                Message("Close the game before importing savefiles so nothing gets overwritten while running.");
                return;
            }
            string siblingIni;
            string srcSaves = ResolveSourceSavesDir(picked, out siblingIni);
            if (srcSaves == null)
            {
                Message(
                    "Could not find a \"saves\" folder inside:\n" + picked + "\n\n" +
                    "Where to look:\n" +
                    "\u2022 Another Kestrel / Leonida / launcher folder: pick the folder itself or its data\\7952987A\\saves subfolder.\n" +
                    "\u2022 Standalone larp (no launcher): %LOCALAPPDATA%\\larp\\7952987A\\saves");
                return;
            }
            string dstSaves = SavesDir();
            if (string.Equals(System.IO.Path.GetFullPath(srcSaves).TrimEnd('\\'), System.IO.Path.GetFullPath(dstSaves).TrimEnd('\\'), StringComparison.OrdinalIgnoreCase))
            {
                Message("That is already this install's own saves folder.");
                return;
            }
            int srcFiles = Directory.GetFiles(srcSaves, "*", SearchOption.AllDirectories).Length;
            if (srcFiles == 0)
            {
                Message("The selected saves folder is empty:\n" + srcSaves);
                return;
            }
            try
            {
                string backupNote = "";
                if (Directory.Exists(dstSaves) && Directory.GetFiles(dstSaves, "*", SearchOption.AllDirectories).Length > 0)
                {
                    string stamp = DateTime.Now.ToString("yyyyMMdd-HHmmss");
                    string backupDir = System.IO.Path.Combine(_appDir, "data", "7952987A", "saves.backup-" + stamp);
                    Directory.Move(dstSaves, backupDir);
                    backupNote = "\n\nYour previous saves were backed up to:\n" + backupDir;
                }
                CopyDirectoryRecursive(srcSaves, dstSaves);

                string iniNote = "";
                if (siblingIni != null)
                {
                    var askIni = MessageBox.Show(
                        this,
                        "Imported " + srcFiles + " save file(s) successfully!" + backupNote + "\n\nAlso copy the in-game settings.ini found beside those saves?",
                        Brand.Name + " — Import Savefile",
                        MessageBoxButton.YesNo,
                        MessageBoxImage.Question);
                    if (askIni == MessageBoxResult.Yes)
                    {
                        string dstIni = System.IO.Path.Combine(_appDir, "data", "7952987A", "settings.ini");
                        Directory.CreateDirectory(System.IO.Path.GetDirectoryName(dstIni));
                        File.Copy(siblingIni, dstIni, true);
                        SyncGameGraphics();
                        SaveSettings();
                        iniNote = " (+ settings.ini)";
                    }
                }
                else
                {
                    Message("Imported " + srcFiles + " save file(s) from:\n" + srcSaves + backupNote);
                }
                LaunchStatus("Imported " + srcFiles + " save file(s)" + iniNote + ".", Pal.Green, false);
                if (_page == "settings") Show("settings");
                else if (_page == "setup") Redraw();
            }
            catch (Exception ex)
            {
                Message("Could not import savefiles:\n\n" + ex.Message);
            }
        }

        private void ImportSavesFromPicker()
        {
            using (var dlg = new WinForms.FolderBrowserDialog())
            {
                dlg.Description = "Pick an old Kestrel/Leonida install folder, its data\\7952987A\\saves folder, or %LOCALAPPDATA%\\larp\\7952987A\\saves";
                dlg.ShowNewFolderButton = false;
                if (dlg.ShowDialog() == WinForms.DialogResult.OK && !string.IsNullOrWhiteSpace(dlg.SelectedPath))
                    ImportSavesFromFolder(dlg.SelectedPath);
            }
        }

        private UIElement SavefilesCard()
        {
            var stack = new StackPanel { Margin = new Thickness(14, 2, 10, 2) };
            stack.Children.Add(new TextBlock
            {
                Text = "Transfer savefiles from another build",
                FontFamily = Pal.Semi,
                FontSize = 14,
                Foreground = Pal.Text
            });
            stack.Children.Add(new TextBlock
            {
                Text = CurrentSavesSummary(),
                FontSize = 12,
                Foreground = Directory.Exists(SavesDir()) && Directory.GetFiles(SavesDir(), "*", SearchOption.AllDirectories).Length > 0 ? Pal.Green : Pal.Muted,
                Margin = new Thickness(0, 4, 0, 8)
            });
            stack.Children.Add(new TextBlock
            {
                Text =
                    "Where to find your old saves:\n" +
                    "\u2022 Another Kestrel / Leonida / launcher install: <old folder>\\data\\7952987A\\saves\\ (you can pick the old install folder directly — Kestrel finds the saves inside automatically).\n" +
                    "\u2022 Standalone larp (no launcher): %LOCALAPPDATA%\\larp\\7952987A\\saves\\\n" +
                    "Existing saves in this install are automatically backed up before importing.",
                FontSize = 11.5,
                Foreground = Pal.Muted,
                TextWrapping = TextWrapping.Wrap,
                Margin = new Thickness(0, 0, 0, 12)
            });

            var btns = new WrapPanel();
            var importBtn = PresetPill("Import saves from folder...", false, delegate { ImportSavesFromPicker(); });
            btns.Children.Add(importBtn);

            string larpSaves = StandaloneLarpSavesDir();
            if (Directory.Exists(larpSaves) && Directory.GetFiles(larpSaves, "*", SearchOption.AllDirectories).Length > 0)
            {
                var larpBtn = new Border
                {
                    CornerRadius = new CornerRadius(10),
                    Height = 32,
                    Padding = new Thickness(14, 0, 14, 0),
                    Margin = new Thickness(8, 0, 0, 0),
                    Background = Pal.Input,
                    BorderBrush = Pal.Dim,
                    BorderThickness = new Thickness(1),
                    Cursor = Cursors.Hand,
                    Child = new TextBlock { Text = "Import from %LOCALAPPDATA%\\larp", FontFamily = Pal.Semi, FontSize = 12, Foreground = Pal.Text, VerticalAlignment = VerticalAlignment.Center }
                };
                larpBtn.MouseEnter += delegate { larpBtn.Background = Pal.RowHover; larpBtn.BorderBrush = Pal.Text; };
                larpBtn.MouseLeave += delegate { larpBtn.Background = Pal.Input; larpBtn.BorderBrush = Pal.Dim; };
                larpBtn.MouseLeftButtonUp += delegate { ImportSavesFromFolder(larpSaves); };
                btns.Children.Add(larpBtn);
            }

            var openBtn = new Border
            {
                CornerRadius = new CornerRadius(10),
                Height = 32,
                Padding = new Thickness(14, 0, 14, 0),
                Margin = new Thickness(8, 0, 0, 0),
                Background = Pal.Input,
                BorderBrush = Pal.Line,
                BorderThickness = new Thickness(1),
                Cursor = Cursors.Hand,
                Child = new TextBlock { Text = "Open saves folder", FontFamily = Pal.Semi, FontSize = 12, Foreground = Pal.Muted, VerticalAlignment = VerticalAlignment.Center }
            };
            openBtn.MouseEnter += delegate { openBtn.Background = Pal.RowHover; openBtn.BorderBrush = Pal.Dim; };
            openBtn.MouseLeave += delegate { openBtn.Background = Pal.Input; openBtn.BorderBrush = Pal.Line; };
            openBtn.MouseLeftButtonUp += delegate
            {
                try { Directory.CreateDirectory(SavesDir()); OpenExplorer(SavesDir()); } catch { }
            };
            btns.Children.Add(openBtn);
            stack.Children.Add(btns);

            return new Border
            {
                CornerRadius = new CornerRadius(10),
                Background = Pal.Panel,
                BorderBrush = Pal.Line,
                BorderThickness = new Thickness(1),
                Padding = new Thickness(4, 12, 4, 12),
                Margin = new Thickness(0, 12, 0, 0),
                Child = stack
            };
        }

        private Border PresetPill(string label, bool active, Action click)
        {
            var b = new Border
            {
                CornerRadius = new CornerRadius(10),
                Height = 32,
                Padding = new Thickness(14, 0, 14, 0),
                Background = active ? Pal.Input : Pal.Red,
                BorderBrush = active ? Pal.Green : Pal.Red,
                BorderThickness = new Thickness(1),
                Cursor = active ? Cursors.Arrow : Cursors.Hand,
                Child = new TextBlock
                {
                    Text = active ? label + " (Active)" : label,
                    FontFamily = Pal.Semi,
                    FontSize = 12,
                    Foreground = active ? Pal.Green : Brushes.White,
                    VerticalAlignment = VerticalAlignment.Center
                }
            };
            if (!active)
            {
                b.MouseEnter += delegate { b.Background = Pal.RedHover; b.BorderBrush = Pal.RedHover; };
                b.MouseLeave += delegate { b.Background = Pal.Red; b.BorderBrush = Pal.Red; };
                b.MouseLeftButtonUp += delegate { click(); };
            }
            return b;
        }

        private ScrollViewer _setupScroll;

        private UIElement BuildSetup()
        {
            _warnings = null;
            _folderCheck = null;
            _helpTitle = _helpText = null;
            bool easy = _setupStep == 0;
            var page = new Grid { Background = new SolidColorBrush(Color.FromArgb(200, 9, 9, 12)) };
            var card = new Grid { MaxWidth = 1050, Margin = new Thickness(36, 16, 36, 14) };
            card.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            card.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
            card.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            var head = new DockPanel { Margin = new Thickness(0, 0, 0, 10) };
            var modes = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
            DockPanel.SetDock(modes, Dock.Right);
            modes.Children.Add(PresetPill("Easy", easy, delegate { ChooseSetup(0); }));
            modes.Children.Add(PresetPill("Advanced", !easy, delegate { ChooseSetup(1); }));
            foreach (FrameworkElement mode in modes.Children) mode.Margin = new Thickness(8, 0, 0, 0);
            head.Children.Add(modes);
            head.Children.Add(Slant(new TextBlock { Text = "Setup", FontFamily = Pal.Heavy, FontStyle = FontStyles.Italic, FontSize = 29 }));
            card.Children.Add(head);

            var rows = new StackPanel { Margin = new Thickness(0, 0, 10, 0) };
            rows.Children.Add(PresetSwitcherBar(easy));
            if (easy) {
                rows.Children.Add(SettingRow(Opts.Get("resolution"), true));
                foreach (string key in new[] { "hud_placement", "hud_scale", "hud_edge", "hud_bottom" })
                    rows.Children.Add(SettingRow(Opts.Get(key), key == "hud_placement"));
                foreach (string key in new[] { "frame_generation", "upscaler", "upscaler_mode", "title_taa" })
                    rows.Children.Add(SettingRow(Opts.Get(key), false));
                if (!GameFolderOk()) {
                    rows.Children.Add(SettingRow(Opts.Get("game_dir"), true));
                    rows.Children.Add(FolderCheck());
                }
                rows.Children.Add(SavefilesCard());
            } else {
                foreach (var t in Tabs) {
                    rows.Children.Add(GroupHeading(t[1]));
                    if (t[0] == "dependencies") { BuildDependenciesList(rows); continue; }
                    foreach (var key in TabKeys(t[0])) {
                        string heading = GroupBefore(key);
                        if (heading != null) rows.Children.Add(GroupHeading(heading));
                        rows.Children.Add(SettingRow(Opts.Get(key), true));
                    }
                    if (t[0] == "game") { rows.Children.Add(FolderCheck()); rows.Children.Add(SavefilesCard()); }
                    if (t[0] == "graphics") rows.Children.Add(WarningsBlock());
                }
            }
            _setupScroll = new ScrollViewer { HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Content = rows, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, FocusVisualStyle = null };
            Grid.SetRow(_setupScroll, 1);
            card.Children.Add(_setupScroll);
            var foot = new DockPanel { Margin = new Thickness(0, 10, 0, 0) };
            var finish = SolidButton("Finish setup", delegate {
                if (!GameFolderOk()) {
                    if (easy) _setupScroll.ScrollToEnd(); else _setupScroll.ScrollToHome();
                    Message("Choose a valid game folder and check that bin/kestrel.exe is installed.");
                    return;
                }
                Set("setup_done", "1");
                Show("play");
            });
            DockPanel.SetDock(finish, Dock.Right);
            foot.Children.Add(finish);
            foot.Children.Add(new TextBlock { Text = easy ? "Changes save automatically. Open Advanced for all settings." : "All settings save automatically. Switch to Easy for the essentials.",
                Foreground = Pal.Muted, VerticalAlignment = VerticalAlignment.Center, FontSize = 12.5 });
            Grid.SetRow(foot, 2);
            card.Children.Add(foot);
            page.Children.Add(card);
            return page;
        }

        private void ChooseSetup(int mode)
        {
            if (_setupStep == mode) return;
            _setupStep = mode;
            _setupScroll = null;
            Redraw();
        }

        private void Redraw()
        {
            double offset = _setupScroll == null ? 0 : _setupScroll.VerticalOffset;
            _content.Children.Clear();
            _content.Children.Add(BuildSetup());
            _setupScroll.ScrollToVerticalOffset(offset);
        }

        private Border SolidButton(string label, MouseButtonEventHandler click)
        {
            var text = new TextBlock
            {
                Text = label,
                FontFamily = Pal.Semi,
                FontSize = 14.5,
                Foreground = Brushes.White,
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center
            };
            var b = new Border { CornerRadius=new CornerRadius(12), MinWidth = 150, Height = 44, Padding = new Thickness(24, 0, 24, 0), Background = Pal.Red, Cursor = Cursors.Hand, Child = text };
            b.MouseEnter += delegate { b.Background = Pal.RedHover; };
            b.MouseLeave += delegate { b.Background = Pal.Red; };
            b.MouseLeftButtonUp += click;
            return b;
        }

        // ---------------------------------------------------------------- launching

        // Slants a heavy title like the logo's L, whichever faces the font has.
        private static TextBlock Slant(TextBlock t)
        {
            t.FontStyle = FontStyles.Normal;
            t.RenderTransformOrigin = new Point(0, 1);
            t.RenderTransform = new SkewTransform(-10, 0);
            t.HorizontalAlignment = HorizontalAlignment.Left;
            TextOptions.SetTextFormattingMode(t, TextFormattingMode.Ideal);
            return t;
        }

        private static void SetIf(ProcessStartInfo psi, string variable, string value)
        {
            if (!string.IsNullOrWhiteSpace(value) && value != Opts.InGame) psi.EnvironmentVariables[variable] = value;
        }

        private static void SeedAtlasTables(string dir)
        {
            Directory.CreateDirectory(dir);
            var assembly = typeof(Program).Assembly;
            foreach (string resource in assembly.GetManifestResourceNames())
            {
                if (!resource.StartsWith("atlas-table.", StringComparison.Ordinal)) continue;
                // build.ps1 embeds the tables gzipped (14 MB of text, about a tenth of that packed).
                bool packed = resource.EndsWith(".gz", StringComparison.Ordinal);
                string name = resource.Substring("atlas-table.".Length);
                if (packed) name = name.Substring(0, name.Length - 3);
                string path = System.IO.Path.Combine(dir, name);
                if (File.Exists(path)) continue;
                string temp = path + "." + Guid.NewGuid().ToString("N") + ".tmp";
                try
                {
                    using (var raw = assembly.GetManifestResourceStream(resource))
                    using (var src = packed ? (Stream)new System.IO.Compression.GZipStream(raw, System.IO.Compression.CompressionMode.Decompress) : raw)
                    using (var dest = File.Create(temp)) src.CopyTo(dest);
                    try { File.Move(temp, path); }
                    catch (IOException) { if (!File.Exists(path)) throw; }
                }
                finally { if (File.Exists(temp)) File.Delete(temp); }
            }
        }

        // Only inspect proxy filenames adjacent to our own runtime. Never load a DLL to identify it.
        internal static string ProxyConflict(string directory)
        {
            foreach (string file in new[] { "dxgi.dll", "version.dll", "winmm.dll", "winhttp.dll", "d3d12.dll", "dbghelp.dll", "wininet.dll", "dinput8.dll" })
            {
                string path = System.IO.Path.Combine(directory, file);
                if (!File.Exists(path)) continue;
                try
                {
                    var info = System.Diagnostics.FileVersionInfo.GetVersionInfo(path);
                    if (((info.ProductName ?? "") + " " + info.FileDescription).IndexOf("OptiScaler", StringComparison.OrdinalIgnoreCase) >= 0)
                        return file + " (" + (info.ProductVersion ?? "unknown version") + ")";
                }
                catch (IOException) { return file + " (unreadable)"; }
                catch (UnauthorizedAccessException) { return file + " (access denied)"; }
            }
            return null;
        }

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern bool CreateHardLink(string newFile, string existingFile, IntPtr security);

        // The installer ships one copy of each file bin\OptiScalerRuntime shares
        // with bin\ (kestrel.exe, XeSS, D3D12, shader-replace): its shared.txt
        // lists them as "<path in the folder>|<path in bin>" (tools/share-optiscaler-files.py).
        // They are hard-linked here, or copied where the drive cannot link, and
        // again when bin's file changed (an update). Without shared.txt the
        // folder holds full copies, as before 3.7. Returns null or what failed.
        internal static string ShareOptiScalerFiles(string binDir, string folder)
        {
            string list = System.IO.Path.Combine(folder, "shared.txt");
            if (!File.Exists(list)) return null;
            foreach (string raw in File.ReadAllLines(list))
            {
                string line = raw.Trim();
                if (line.Length == 0 || line.StartsWith("#")) continue;
                int bar = line.IndexOf('|');
                string target = bar > 0 ? Inside(folder, line.Substring(0, bar)) : null;
                string source = bar > 0 ? Inside(binDir, line.Substring(bar + 1)) : null;
                if (target == null || source == null) return "shared.txt: " + line;
                var s = new FileInfo(source);
                if (!s.Exists) return "missing bin\\" + line.Substring(bar + 1);
                var t = new FileInfo(target);
                if (t.Exists && t.Length == s.Length && t.LastWriteTimeUtc == s.LastWriteTimeUtc) continue;
                Directory.CreateDirectory(System.IO.Path.GetDirectoryName(target));
                if (t.Exists) { t.IsReadOnly = false; t.Delete(); }
                if (!CreateHardLink(target, source, IntPtr.Zero))
                {
                    File.Copy(source, target, true);
                    File.SetLastWriteTimeUtc(target, s.LastWriteTimeUtc);
                }
            }
            return null;
        }

        // root + relative, or null when it leaves root.
        private static string Inside(string root, string relative)
        {
            string full = System.IO.Path.GetFullPath(System.IO.Path.Combine(root, relative));
            string prefix = System.IO.Path.GetFullPath(root).TrimEnd('\\') + "\\";
            return full.StartsWith(prefix, StringComparison.OrdinalIgnoreCase) ? full : null;
        }

        private void Launch(bool preloadOnly)
        {
            if (PerformanceRules.Resolve(_s, null)) SaveSettings();
            if (_importing) { Message("Wait for the build import to finish."); return; }
            if (_otherProcess != null) {Message("Close the imported game first.");return;}
            if (_running != null)
            {
                Message("The game is already running.");
                return;
            }
            if (!File.Exists(_appExe))
            {
                LaunchStatus("Kestrel runtime missing", Pal.Amber, true);
                Message("bin\\" + Brand.Exe + " is missing from " + _appDir + ".");
                return;
            }
            string launchExe = _appExe;
            if (Get("upscaler") == "optiscaler")
            {
                launchExe = System.IO.Path.Combine(_binDir, "OptiScalerRuntime", Brand.Exe);
                string folder = System.IO.Path.GetDirectoryName(launchExe);
                string shareError;
                try { shareError = ShareOptiScalerFiles(_binDir, folder); }
                catch (Exception ex) { shareError = ex.Message; }
                if (shareError != null)
                {
                    Message("The isolated OptiScaler folder could not be prepared (" + shareError + "). Repair Kestrel or choose another upscaler.");
                    return;
                }
                if (!File.Exists(launchExe) || !File.Exists(System.IO.Path.Combine(folder, "winmm.dll")) ||
                    !File.Exists(System.IO.Path.Combine(folder, "OptiScaler.ini")))
                {
                    Message("The isolated OptiScaler installation is incomplete. Repair Kestrel or choose another upscaler.");
                    return;
                }
            }
            if ((Get("upscaler") == "xess" || Get("upscaler") == "optiscaler") &&
                !File.Exists(System.IO.Path.Combine(System.IO.Path.GetDirectoryName(launchExe), "libxess.dll")))
            {
                Message("The Intel XeSS runtime is missing. Repair Kestrel or choose another upscaler.");
                return;
            }
            string conflict = ProxyConflict(System.IO.Path.GetDirectoryName(_appExe));
            if (conflict != null)
            {
                Message("Possible OptiScaler conflict beside the Kestrel runtime in bin. Move " + conflict + " out of bin before launching. Your game and imported builds are unchanged.");
                return;
            }
            if (!GameFolderOk())
            {
                Message("Choose the folder that holds " + Brand.TitleExe + " first (Settings > Game).");
                _settingsTab = "game";
                Show("settings");
                return;
            }
            SaveSettings();

            string gameDir = Get("game_dir").Trim().Trim('"');
            string cacheDir = System.IO.Path.Combine(_appDir, "cache");
            string dataDir = System.IO.Path.Combine(_appDir, "data");
            Directory.CreateDirectory(cacheDir);
            Directory.CreateDirectory(dataDir);
            Directory.CreateDirectory(System.IO.Path.Combine(_appDir, "logs"));

            string budget = Get("stream_budget").Trim();
            var args = new StringBuilder();
            args.Append("run \"").Append(System.IO.Path.Combine(gameDir, Brand.TitleExe)).Append("\" --execute");
            if (Get("console").IndexOf("Series S", StringComparison.OrdinalIgnoreCase) >= 0) args.Append(" --console series-s");
            if (budget.Length > 0 && !budget.Equals("default", StringComparison.OrdinalIgnoreCase)) args.Append(" --stream-budget ").Append(budget);
            args.Append(" -- -skipToIIS");

            var psi = new ProcessStartInfo
            {
                FileName = launchExe,
                Arguments = args.ToString(),
                WorkingDirectory = _appDir,
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true
            };
            var inherited = new List<string>();
            foreach (string k in psi.EnvironmentVariables.Keys)
                if (k.StartsWith("LARP_", StringComparison.OrdinalIgnoreCase)) inherited.Add(k);
            foreach (var k in inherited) psi.EnvironmentVariables.Remove(k);

            var env = psi.EnvironmentVariables;
            env["LARP_CACHE_DIR"] = cacheDir;
            env["LARP_DATA_DIR"] = dataDir;
            env["KESTREL_VERSION"] = Brand.Version;
            env["KESTREL_GPU_MEMORY"] = GpuMemoryEnabled ? "1" : "0";

            env["LARP_DLSS_PATH"] = FolderOr("dlss_dir", "dlss");
            env["LARP_FSR_PATH"] = FolderOr("fsr_dir", "fsr");
            // The game has only the AMD runtime: with NVIDIA picked, neural rendering stays off.
            bool neuralNvidia = Get("neural_card") == "nvidia";
            env["LARP_NEURAL_DIR"] = neuralNvidia ? FolderOr("neural_dir_nvidia", "dlss5-nvidia") : FolderOr("neural_dir", "dlss5nr");
            string fpsEnv = Get("fps");
            env["LARP_FRAME_RATE"] = string.Equals(fpsEnv, "off", StringComparison.OrdinalIgnoreCase) ? "240" : fpsEnv;
            env["LARP_TRAINER"] = "1";
            env["LARP_DARK_TITLE"] = "1";
            env["LARP_DISPLAY_MODE"] = Get("display_mode");
            string res = Get("resolution");
            if (res != "Title Default") env["LARP_RESOLUTION"] = res;
            env["LARP_PRELOAD_THREADS"] = Get("preload_threads");
            if (Get("pipeline_wait") == "1") env["LARP_PIPELINE_WAIT_MS"] = "8";
            ConfigureHdr(env, Get("hdr") == "1", Get("hdr_paper_white"), Get("hdr_peak"));
            if (Get("vsync") == "1") env["LARP_VSYNC"] = "1";
            // Atlas Package shader options: "auto" leaves the engine's default (on for AMD cards).
            string nativeHalf = Get("native_f16");
            if (nativeHalf != "auto") env["LARP_NATIVE_F16"] = nativeHalf == "on" ? "1" : "0";
            env["LARP_FAST_PERMUTE"] = Get("fast_permute");
            string loopExit = Get("shader_loop_exit");
            if (loopExit == "on" || loopExit == "off") env["LARP_LOOP_EXIT"] = loopExit == "on" ? "1" : "0";
            string joinEdges = Get("shader_join_edges");
            if (joinEdges == "on" || joinEdges == "off") env["LARP_JOIN_EDGES"] = joinEdges == "on" ? "1" : "0";
            if (Get("one_queue") == "1") env["LARP_ONE_QUEUE"] = "1";
            foreach (string key in Opts.AtlasKeys)
            {
                string variable = "LARP_" + key.ToUpperInvariant();
                if (Get(key) == "auto") env.Remove(variable);
                else env[variable] = Get(key);
            }
            env["LARP_OPT_BARRIER_DEDUP"] = Get("opt_barrier_dedup");
            env["LARP_OPT_DRAW_FAST"] = Get("opt_draw_fast");
            env["LARP_OPT_GPU_UPLOAD_STAGING"] = Get("opt_gpu_upload_staging");
            // Ensure texture streaming quality (default Ultra) and any configured Engine tab
            // overrides are written into settings.ini rather than locked via env vars.
            var iniPairs = new List<string[]>();
            string texStream = Get("texture_streaming_quality");
            if (texStream != Opts.InGame) iniPairs.Add(new[] { "texture_streaming_quality", texStream });
            string maxTexUp = Get("max_tex_upgrades");
            if (maxTexUp != Opts.InGame) iniPairs.Add(new[] { "max_tex_upgrades_per_frame", maxTexUp });
            foreach (string ek in Opts.EngineKeys)
            {
                string ev = Get(ek);
                if (ev != Opts.InGame) iniPairs.Add(new[] { ek, ev });
            }
            if (iniPairs.Count > 0) UpdateGameSettingsIni(iniPairs.ToArray());
            SetIf(psi, "LARP_UPSCALER", Get("upscaler"));
            SetIf(psi, "LARP_SHARPENING", Get("sharpening"));
            if (Get("allow_rt") == "0")
                env["LARP_NO_RT"] = "1";
            SetIf(psi, "LARP_TEXTURE_DETAIL", Get("texture_detail"));
            SetIf(psi, "LARP_EXPOSURE", Get("exposure"));
            SetIf(psi, "LARP_CONTRAST", Get("contrast"));
            SetIf(psi, "LARP_SATURATION", Get("saturation"));
            SetIf(psi, "LARP_NEURAL", neuralNvidia ? "off" : Get("neural"));
            SetIf(psi, "LARP_NEURAL_STYLE", Get("neural_style"));
            SetIf(psi, "LARP_NEURAL_STRENGTH", Get("neural_strength"));
            SetIf(psi, "LARP_NEURAL_PRESET", Get("neural_preset"));
            string sync = Get("neural_sync");
            if (sync == "on" || sync == "off") env["LARP_NEURAL_SYNC"] = sync == "on" ? "1" : "0";
            string follow = Get("neural_follow");
            if (follow == "on" || follow == "off") env["LARP_NEURAL_FOLLOW_MOTION"] = follow == "on" ? "1" : "0";

            SetIf(psi, "LARP_LOD_SCALE", Get("lod_scale"));
            SetIf(psi, "LARP_SMALL_CULL", Get("small_cull"));
            SetIf(psi, "LARP_VEHICLE_LOD_BIAS", Get("vehicle_bias"));
            SetIf(psi, "LARP_VEHICLE_HD_COUNT", Get("vehicle_hd"));
            SetIf(psi, "LARP_VEHICLE_TEXTURES", Get("vehicle_tex"));
            SetIf(psi, "LARP_PARTICLE_QUALITY", Get("particles"));
            SetIf(psi, "LARP_GRASS_LOD", Get("grass"));
            SetIf(psi, "LARP_TREE_QUALITY", Get("trees"));

            env["LARP_CONTROLS"] = Get("controls");
            env["LARP_PROMPTS"] = Get("prompts");
            env["LARP_DS_TRIGGERS"] = Get("ds_triggers") == "1" ? "1" : "0";
            if (Get("direct_mouse") == "1")
            {
                env["LARP_MOUSE_CAMERA"] = "direct";
                SetIf(psi, "LARP_MOUSE_CAMERA_SENS", Get("mouse_sens").Trim());
            }
            if (Get("first_person") == "1") env["LARP_FIRST_PERSON"] = "1";
            if (Get("kb_driving") == "1") env["LARP_KEYBOARD_DRIVING"] = "1";

            // LARP_GPU_TIMING makes every submission wait for the GPU: never passed on.
            env.Remove("LARP_GPU_TIMING");
            if (Get("diag_log") == "1" || Get("diag_frames") == "1") env["LARP_DIAG_LOG"] = Get("diag_frames") == "1" ? "2" : "1";
            if (Get("cpu_profile") == "1")
            {
                env["LARP_CPU_PROFILE"] = "1";
                if (!env.ContainsKey("LARP_DIAG_LOG")) env["LARP_DIAG_LOG"] = "1";
            }

            string mode = Get("pipeline_mode");
            string preNote = "";
            if (mode == "compile-all" && !preloadOnly) env["LARP_PIPELINE_KEEP_ALL"] = "1";
            if (preloadOnly)
            {
                env["LARP_PRELOAD"] = "1";
                env["LARP_PIPELINE_BUILD_ALL"] = "1";
                if (mode == "used-first")
                {
                    string used = System.IO.Path.Combine(cacheDir, "pipelines", "used-pipelines.txt");
                    if (!File.Exists(used) || new FileInfo(used).Length == 0)
                    {
                        Message("No shaders have been recorded yet. Play once with Shader compiling on \"Used first\", then build the shader cache.");
                        return;
                    }
                    string cleared = ClearAmdCache();
                    if (cleared == null) return;
                    preNote = cleared + Environment.NewLine;
                    env["LARP_PIPELINE_USED_ONLY"] = "1";
                }
            }

            if (Get("weather_recovery") == "1") env["LARP_WEATHER_FIX"] = "1";
            foreach (var part in Get("overrides").Split(new[] { ';', '\r', '\n' }, StringSplitOptions.RemoveEmptyEntries))
            {
                int eq = part.IndexOf('=');
                if (eq <= 0) continue;
                string k = part.Substring(0, eq).Trim();
                if (k.Length > 0) env[k] = part.Substring(eq + 1).Trim();
            }

            env["LARP_CACHE_DIR"] = cacheDir;
            env["LARP_DATA_DIR"] = dataDir;
            preNote += "Build: " + ("Kestrel " + Brand.Version) + Environment.NewLine;
            preNote += "GPU memory mode = " + env["KESTREL_GPU_MEMORY"] + Environment.NewLine;
            // Deliberate opt-in only. Do not pass unrelated variables from other builds.
            if (Environment.GetEnvironmentVariable("KESTREL_DRED") == "1"
                || (Environment.GetEnvironmentVariable("LARP_D3D12_DRED") == "1" && env["LARP_D3D12_DRED"] == null))
                env["LARP_D3D12_DRED"] = "1";
            if (env["LARP_D3D12_DRED"] == "0") env.Remove("LARP_D3D12_DRED");
            if (env["LARP_D3D12_DRED"] != null)
                preNote += "DRED requested for GPU crash diagnosis." + Environment.NewLine;
            preNote += PerformanceRules.Configure21(env, Get);
            preNote += PerformanceRules.Prepare(env, preloadOnly);
            bool wideOutput = ConfigureAspect(env, res);
            env["LARP_HUD_PLACEMENT"] = wideOutput ? Get("hud_placement") : "centered";
            env["LARP_HUD_SCALE"] = wideOutput ? Get("hud_scale") : "100%";
            env["KESTREL_HUD_EDGE"] = Get("hud_edge");
            env["KESTREL_HUD_BOTTOM"] = Get("hud_bottom");
            env["KESTREL_CAPTURE_DEFAULTS"] = "1";
            ConfigureRendering(env);
            if (env["LARP_CHUNKS"] == "1" || env["LARP_MIDLAYER_BUDGET"] == "1" || env["LARP_TEX_LINKS"] == "1")
            {
                try { SeedAtlasTables(System.IO.Path.Combine(cacheDir, "pipelines")); }
                catch (Exception ex) { LaunchStatus("Cannot prepare Atlas tables: " + ex.Message, Pal.Red, true); return; }
            }

            try
            {
                if (_playLog != null) _playLog.Close();
                var log = _playLog = PlayLog.Open(_logFile,
                    "=== Launcher started at " + DateTime.Now.ToString("yyyy-MM-dd HH:mm:ss") + " ===" + Environment.NewLine +
                    preNote + "Command: " + launchExe + " " + psi.Arguments + Environment.NewLine);

                var lockedBefore = LockedAmdCacheFiles();
                psi.EnvironmentVariables.Remove("KESTREL_STARTUP_HWND");
                if (!preloadOnly) psi.EnvironmentVariables["KESTREL_STARTUP_HWND"] = new WindowInteropHelper(this).Handle.ToInt64().ToString();
                var proc = new Process { StartInfo = psi, EnableRaisingEvents = true };
                proc.OutputDataReceived += (s, e) => AppendLogLine(proc, log, e.Data);
                proc.ErrorDataReceived += (s, e) => AppendLogLine(proc, log, e.Data);
                proc.Exited += delegate
                {
                    int code = -1;
                    try { code = proc.ExitCode; } catch { }
                    Dispatcher.BeginInvoke(new Action(() =>
                    {
                        if(_loading!=null)_loading.Close();
                        if(_hiddenLoading!=null)_hiddenLoading.Close();
                        _running = null;
                        if (!_buildingCache) {
                            LoadGraphicsDefaults();
                            SyncGameGraphics();
                            SaveSettings();
                            if (_page == "settings") Show("settings");
                        }
                        if(_restoreAfterPlay){_restoreAfterPlay=false;WindowState=_restoreMaximized?WindowState.Maximized:WindowState.Normal;}
                        UpdatePlayback();
                        bool wasBuilding = _buildingCache;
                        _buildingCache = false;
                        string status = !wasBuilding ? "Game closed" : code == 0 ? "Shader cache built"
                            : code == 2 ? "Shader cache partially built" : "Shader cache build failed";
                        if (code == 32) status = "Pipeline memory exhausted. Close other GPU apps before retrying.";
                        LaunchStatus(status + " (code " + code + ")", code == 0 ? (Brush)Pal.Green : Pal.Amber, code != 0);
                        RefreshPlayButton();
                    }));
                };
                proc.Start();
                if (!preloadOnly) AppendLogLine(proc, log, SetGamePriority(proc));
                proc.BeginOutputReadLine();
                proc.BeginErrorReadLine();
                _running = proc; if(!preloadOnly)StartArtwork(proc, wideOutput); UpdatePlayback();
                _buildingCache = preloadOnly;
                WatchAmdCache(proc, lockedBefore);
                LaunchStatus(preloadOnly ? "Building the shader cache: it closes by itself when done" : "Running", Pal.Text, false);
                RefreshPlayButton();
            }
            catch (Exception ex)
            {
                LaunchStatus("Launch failed (" + ex.HResult + ")", Pal.Amber, true);
                Message("The game did not start:\n" + ex.Message);
            }
        }

        private string FolderOr(string key, string binSub)
        {
            string v = Get(key).Trim().Trim('"');
            return v.Length == 0 ? System.IO.Path.Combine(_binDir, binSub) : v;
        }

        private void Message(string text)
        {
            MessageBox.Show(this, text, Brand.Name, MessageBoxButton.OK, MessageBoxImage.Information);
        }

        private static string SetGamePriority(Process game)
        {
            try
            {
                game.PriorityClass = ProcessPriorityClass.High;
                game.Refresh();
                return "Kestrel game priority = " + game.PriorityClass;
            }
            catch (Exception e) // Priority is best effort. Never interrupt a successful launch.
            {
                return "Kestrel could not confirm High game priority. " + e.Message;
            }
        }

        private void AppendLogLine(Process source, PlayLog log, string line)
        {
            if (line == null) return;
            try
            {
                // Disk logging must never decide whether the player can see the game.
                if (log != null) log.Line(line);
                string plain = PlayLog.Plain(line.Trim());
                if (plain.Length == 0) return;
                Dispatcher.BeginInvoke(new Action(() =>
                {
                    if(source != _running)return;
                    var startup=_loading??_hiddenLoading;
                    if(startup!=null)startup.Observe(plain); _logTailText = plain;
                    if (_logTail != null) _logTail.Text = plain;
                    const string prefix="kestrel preload: ";
                    int pos=_buildingCache?plain.IndexOf(prefix,StringComparison.Ordinal):-1;
                    if(pos>=0)ShowStatus(plain.Substring(pos+prefix.Length).Trim()+" (closes by itself when done)",Pal.Text);
                }));
            }
            catch { }
        }

        // ---------------------------------------------------------------- AMD shader cache

        private static string AmdCacheDir()
        {
            return System.IO.Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "AMD", "DxcCache");
        }

        // The .parc files a running program holds open (an exclusive open fails).
        private static HashSet<string> LockedAmdCacheFiles()
        {
            var locked = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            try
            {
                string dir = AmdCacheDir();
                if (!Directory.Exists(dir)) return locked;
                foreach (string f in Directory.GetFiles(dir, "*.parc"))
                {
                    try { using (new FileStream(f, FileMode.Open, FileAccess.Read, FileShare.None)) { } }
                    catch (IOException) { locked.Add(System.IO.Path.GetFileName(f)); }
                    catch (UnauthorizedAccessException) { }
                }
            }
            catch { }
            return locked;
        }

        // Learns this game's AMD cache file prefix: the files it holds open a
        // while after its start that nothing held before.
        private void WatchAmdCache(Process proc, HashSet<string> lockedBefore)
        {
            System.Threading.ThreadPool.QueueUserWorkItem(delegate
            {
                foreach (int wait in new[] { 60000, 120000 })
                {
                    System.Threading.Thread.Sleep(wait);
                    try { if (proc.HasExited) return; } catch { return; }
                    var prefixes = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                    foreach (string f in LockedAmdCacheFiles())
                        if (!lockedBefore.Contains(f)) prefixes.Add(f.Split('.')[0]);
                    if (prefixes.Count == 1)
                    {
                        string prefix = System.Linq.Enumerable.First(prefixes);
                        Dispatcher.BeginInvoke(new Action(() => { if (Get("amd_cache_prefix") != prefix) Set("amd_cache_prefix", prefix); }));
                        return;
                    }
                }
            });
        }

        // Deletes this game's AMD shader cache files, after asking; what was done, or null to stop.
        private string ClearAmdCache()
        {
            string prefix = Get("amd_cache_prefix");
            if (string.IsNullOrEmpty(prefix))
            {
                Message("The launcher has not found AMD's shader cache file for this game yet. Play once and keep the game running for two minutes, then build again.");
                return null;
            }
            string dir = AmdCacheDir();
            string[] files = Directory.Exists(dir) ? Directory.GetFiles(dir, prefix + ".*.parc") : new string[0];
            long bytes = 0;
            foreach (string f in files) bytes += new FileInfo(f).Length;
            if (files.Length > 0)
            {
                var answer = MessageBox.Show(this,
                    "This deletes AMD's shader cache for this game (" + files.Length + " files, " + (bytes / (1024 * 1024)) + " MB in " + dir +
                    ") and then builds only the shaders you have played with, so they fit in it. The driver rebuilds the cache as you play. Continue?",
                    Brand.Name, MessageBoxButton.YesNo, MessageBoxImage.Question);
                if (answer != MessageBoxResult.Yes) return null;
            }
            foreach (string f in files)
            {
                try { File.Delete(f); }
                catch (Exception ex)
                {
                    Message("Could not delete " + System.IO.Path.GetFileName(f) + " (is the game still running?):\n" + ex.Message);
                    return null;
                }
            }
            return "Cleared AMD's shader cache for this game: " + files.Length + " files, " + (bytes / (1024 * 1024)) + " MB (" + prefix + ".*.parc)";
        }

        // ---------------------------------------------------------------- small tools

        private string BuildBadge()
        {
            try
            {
                string bt = System.IO.Path.Combine(_appDir, "BUILD.txt");
                if (File.Exists(bt))
                {
                    string line = File.ReadAllText(bt).Trim();
                    int idx = line.IndexOf(" - bin\\", StringComparison.Ordinal);
                    if (idx > 0) return line.Substring(0, idx).Trim();
                    return line.Length > 40 ? line.Substring(0, 40) : line;
                }
            }
            catch { }
            return "Release build";
        }

        private void OpenExplorer(string path)
        {
            if (Directory.Exists(path)) Process.Start("explorer.exe", "\"" + path + "\"");
        }

        private void OpenInEditor(string path)
        {
            if (!File.Exists(path))
            {
                string example = System.IO.Path.Combine(_appDir, "controls.example.ini");
                if (File.Exists(example)) File.Copy(example, path);
            }
            if (File.Exists(path)) Process.Start(new ProcessStartInfo("notepad.exe", "\"" + path + "\"") { UseShellExecute = true });
        }

        private void OpenLog()
        {
            if (File.Exists(_logFile)) Process.Start(new ProcessStartInfo("notepad.exe", "\"" + _logFile + "\"") { UseShellExecute = true });
            else Message("There is no play log yet: play once first.");
        }

        private void RunZipLogs()
        {
            if (!File.Exists(_appExe)) return;
            try
            {
                var p = Process.Start(new ProcessStartInfo
                {
                    FileName = _appExe,
                    Arguments = "zip-logs",
                    WorkingDirectory = _appDir,
                    UseShellExecute = false,
                    CreateNoWindow = true
                });
                p.WaitForExit(5000);
                OpenExplorer(System.IO.Path.Combine(_appDir, "logs"));
            }
            catch (Exception ex)
            {
                Message("Zipping the logs failed: " + ex.Message);
            }
        }

        private sealed class IssueLog
        {
            public string Name;
            public string Text;
            public DateTime Modified;
        }

        private List<IssueLog> ReadIssueLogs()
        {
            var found = new List<IssueLog>();
            string logsDir = System.IO.Path.Combine(_appDir, "logs");
            try
            {
                if (Directory.Exists(logsDir))
                {
                    foreach (string path in Directory.GetFiles(logsDir, "*.log"))
                    {
                        try
                        {
                            var info = new FileInfo(path);
                            string raw;
                            using (var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                            {
                                long start = Math.Max(0, stream.Length - 65536);
                                stream.Position = start;
                                using (var reader = new StreamReader(stream, Encoding.UTF8, true)) raw = reader.ReadToEnd();
                            }
                            found.Add(new IssueLog { Name = "logs/" + info.Name, Text = SanitizeIssueLog(raw), Modified = info.LastWriteTimeUtc });
                        }
                        catch { }
                    }
                }

                string dataDir = System.IO.Path.Combine(_appDir, "data");
                if (Directory.Exists(dataDir))
                {
                    foreach (string subDir in Directory.GetDirectories(dataDir))
                    {
                        string path = System.IO.Path.Combine(subDir, "crashes.log");
                        if (!File.Exists(path)) continue;
                        try
                        {
                            var info = new FileInfo(path);
                            string raw;
                            using (var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                            {
                                long start = Math.Max(0, stream.Length - 65536);
                                stream.Position = start;
                                using (var reader = new StreamReader(stream, Encoding.UTF8, true)) raw = reader.ReadToEnd();
                            }
                            found.Add(new IssueLog { Name = "data/" + info.Directory.Name + "/crashes.log", Text = SanitizeIssueLog(raw), Modified = info.LastWriteTimeUtc });
                        }
                        catch { }
                    }
                }
            }
            catch { }
            found.Sort(delegate(IssueLog a, IssueLog b) { return b.Modified.CompareTo(a.Modified); });
            return found;
        }

        private static string SanitizeIssueLog(string text)
        {
            string profile = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
            if (!string.IsNullOrEmpty(profile))
                text = Regex.Replace(text, Regex.Escape(profile), "<user>", RegexOptions.IgnoreCase);
            string user = Environment.UserName;
            if (!string.IsNullOrEmpty(user))
            {
                text = Regex.Replace(text, Regex.Escape("C:\\Users\\" + user), "C:\\Users\\<user>", RegexOptions.IgnoreCase);
                text = Regex.Replace(text, Regex.Escape("C:/Users/" + user), "C:/Users/<user>", RegexOptions.IgnoreCase);
            }
            return text;
        }

        private static string FindIssueErrorCodes(List<IssueLog> logs)
        {
            var codes = new List<string>();
            var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var codePattern = new Regex(@"(?i)\b(?:0x[0-9a-f]{8}|-\d{7,})\b");
            foreach (var log in logs)
            {
                foreach (string line in log.Text.Split(new[] { '\r', '\n' }, StringSplitOptions.RemoveEmptyEntries))
                {
                    if (!Regex.IsMatch(line, @"(?i)\b(code|error|failed|crash|closed|hresult|exit|exception|assert|status)\b")) continue;
                    foreach (Match match in codePattern.Matches(line))
                    {
                        if (seen.Add(match.Value)) codes.Add(match.Value);
                    }
                }
            }
            return codes.Count == 0 ? "No error code was detected in the available logs." : string.Join(", ", codes.ToArray());
        }

        private static string FindIssueFps(List<IssueLog> logs)
        {
            var summary = new Regex(@"(?i)fps:\s*min=\s*([0-9]+(?:\.[0-9]+)?)\s+avg=\s*([0-9]+(?:\.[0-9]+)?)\s+max=\s*([0-9]+(?:\.[0-9]+)?)");
            var sample = new Regex(@"(?i)\bfps=\s*([0-9]+(?:\.[0-9]+)?)");
            var playSample = new Regex(@"(?i)\b([0-9]+(?:\.[0-9]+)?)\s+fps,");
            foreach (var log in logs)
            {
                bool diagnostic = log.Name.StartsWith("logs/diag-", StringComparison.OrdinalIgnoreCase);
                bool play = string.Equals(log.Name, "logs/play.log", StringComparison.OrdinalIgnoreCase);
                if (!diagnostic && !play) continue;
                string[] lines = log.Text.Split(new[] { '\r', '\n' }, StringSplitOptions.RemoveEmptyEntries);
                for (int i = lines.Length - 1; i >= 0; i--)
                {
                    Match m = diagnostic ? summary.Match(lines[i]) : Match.Empty;
                    if (m.Success) return m.Groups[2].Value + " FPS average (latest diagnostic summary)";
                    m = diagnostic ? sample.Match(lines[i]) : playSample.Match(lines[i]);
                    if (m.Success) return m.Groups[1].Value + (diagnostic ? " FPS (latest diagnostic sample)" : " FPS (last play-log sample)");
                }
            }
            return "Not recorded in available logs";
        }

        private static string BuildIssueLogExcerpt(List<IssueLog> logs)
        {
            var sb = new StringBuilder();
            const int maxChars = 4000;
            foreach (var log in logs)
            {
                string text = log.Text.Trim();
                if (text.Length == 0) continue;
                string block = "--- " + log.Name + " ---\n" + text + "\n";
                int remaining = maxChars - sb.Length;
                if (remaining <= 0) break;
                if (block.Length > remaining)
                {
                    int keep = Math.Max(0, remaining - 40);
                    block = "--- " + log.Name + " (tail, shortened) ---\n" + text.Substring(Math.Max(0, text.Length - keep)) + "\n";
                }
                sb.Append(block);
                if (sb.Length >= maxChars) break;
            }
            return sb.ToString().Trim();
        }

        private string CreateIssueLogZip()
        {
            if (!File.Exists(_appExe)) return null;
            string logsDir = System.IO.Path.Combine(_appDir, "logs");
            DateTime started = DateTime.UtcNow.AddSeconds(-1);
            try
            {
                Directory.CreateDirectory(logsDir);
                using (var p = Process.Start(new ProcessStartInfo
                {
                    FileName = _appExe,
                    Arguments = "zip-logs",
                    WorkingDirectory = _appDir,
                    UseShellExecute = false,
                    CreateNoWindow = true,
                    WindowStyle = ProcessWindowStyle.Hidden
                }))
                {
                    if (p == null || !p.WaitForExit(10000)) return null;
                }
                string newest = null;
                DateTime newestAt = started;
                foreach (string path in Directory.GetFiles(logsDir, "larp-logs-*.zip"))
                {
                    DateTime at = File.GetLastWriteTimeUtc(path);
                    if (at >= newestAt) { newest = path; newestAt = at; }
                }
                return newest;
            }
            catch { return null; }
        }

        private void ShowIssueReport()
        {
            var logs = ReadIssueLogs();
            var work = System.Windows.Forms.Screen.FromHandle(new System.Windows.Interop.WindowInteropHelper(this).Handle).WorkingArea;
            var transform = PresentationSource.FromVisual(this).CompositionTarget.TransformFromDevice;
            double availableHeight = work.Height * transform.M22;
            double availableWidth = work.Width * transform.M11;
            var dialog = new Window
            {
                Title = "Report a problem to GitHub",
                Owner = this,
                Width = Math.Min(620, availableWidth),
                Height = Math.Min(650, availableHeight),
                MinWidth = Math.Min(540, availableWidth),
                MinHeight = Math.Min(560, availableHeight),
                WindowStartupLocation = WindowStartupLocation.CenterOwner,
                ResizeMode = ResizeMode.CanResize,
                Background = Pal.Bg,
                Foreground = Pal.Text,
                FontFamily = Pal.Ui,
                FontSize = 13
            };

            var root = new DockPanel { Margin = new Thickness(24) };
            var footer = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right, Margin = new Thickness(0, 16, 0, 0) };
            DockPanel.SetDock(footer, Dock.Bottom);
            root.Children.Add(footer);
            var cancel = new Button { Content = "Cancel", MinWidth = 100, Height = 38, Margin = new Thickness(0, 0, 10, 0), Padding = new Thickness(14, 0, 14, 0), Background = Pal.Panel, Foreground = Pal.Text, BorderBrush = Pal.Line };
            cancel.Click += delegate { dialog.Close(); };
            footer.Children.Add(cancel);
            var open = new Button { Content = "Continue to GitHub", MinWidth = 160, Height = 38, Padding = new Thickness(14, 0, 14, 0), Background = Pal.Red, Foreground = Brushes.White, BorderBrush = Pal.Red };
            footer.Children.Add(open);

            var fields = new StackPanel();
            var scroll = new ScrollViewer { VerticalScrollBarVisibility = ScrollBarVisibility.Auto, Content = fields };
            root.Children.Add(scroll);
            fields.Children.Add(new TextBlock { Text = "Tell us what happened", FontFamily = Pal.Heavy, FontSize = 22, Foreground = Pal.Text, Margin = new Thickness(0, 0, 0, 8) });
            fields.Children.Add(new TextBlock
            {
                Text = "Add a short title and explain what happened. Launcher version, engine build, detected error codes, and FPS from diagnostics are added automatically when available. You don't need to type error codes.",
                TextWrapping = TextWrapping.Wrap,
                Foreground = Pal.Muted,
                Margin = new Thickness(0, 0, 0, 16)
            });

            fields.Children.Add(new TextBlock { Text = "Issue title", Foreground = Pal.Text, Margin = new Thickness(0, 0, 0, 5) });
            var title = Box("");
            title.MaxLength = 120;
            title.ToolTip = "Short summary of the problem";
            fields.Children.Add(title);

            fields.Children.Add(new TextBlock { Text = "What happened?", Foreground = Pal.Text, Margin = new Thickness(0, 14, 0, 5) });
            var explanation = new TextBox
            {
                Height = 125,
                AcceptsReturn = true,
                TextWrapping = TextWrapping.Wrap,
                VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
                Background = Pal.Input,
                Foreground = Pal.Text,
                CaretBrush = Brushes.White,
                BorderBrush = Pal.Line,
                BorderThickness = new Thickness(1),
                Padding = new Thickness(10),
                FontSize = 13,
                MaxLength = 1400
            };
            fields.Children.Add(explanation);

            string fpsFound = FindIssueFps(logs);
            fields.Children.Add(new TextBlock { Text = "FPS", Foreground = Pal.Text, Margin = new Thickness(0, 14, 0, 5) });
            var fps = Box(fpsFound == "Not recorded in available logs" ? "" : fpsFound);
            fps.MaxLength = 80;
            fields.Children.Add(fps);
            fields.Children.Add(new TextBlock
            {
                Text = fpsFound == "Not recorded in available logs"
                    ? "FPS wasn't recorded in the available logs. Enter an approximate FPS if you know it, or leave this blank."
                    : "Filled from the latest diagnostic log; edit it if you want to report a different moment.",
                TextWrapping = TextWrapping.Wrap,
                Foreground = Pal.Dim,
                Margin = new Thickness(0, 4, 0, 0)
            });

            var includeLogs = new CheckBox
            {
                Content = "Prepare sanitized logs for this report (local preview + ZIP)",
                IsChecked = false,
                Foreground = Pal.Text,
                Margin = new Thickness(0, 16, 0, 4)
            };
            fields.Children.Add(includeLogs);
            fields.Children.Add(new TextBlock
            {
                Text = "Log excerpts are kept strictly local and are never placed into the GitHub URL. Review or edit the preview below, copy it to paste into the issue body, or attach the sanitized ZIP generated in the logs folder.",
                TextWrapping = TextWrapping.Wrap,
                Foreground = Pal.Dim
            });

            string localExcerpt = BuildIssueLogExcerpt(logs);
            var previewPanel = new StackPanel { Visibility = Visibility.Collapsed, Margin = new Thickness(0, 10, 0, 0) };
            var previewHeader = new DockPanel { Margin = new Thickness(0, 0, 0, 6) };
            var copyExcerpt = new Button
            {
                Content = "Copy log excerpt",
                MinWidth = 130,
                Height = 28,
                Padding = new Thickness(10, 0, 10, 0),
                Background = Pal.Panel,
                Foreground = Pal.Text,
                BorderBrush = Pal.Line
            };
            DockPanel.SetDock(copyExcerpt, Dock.Right);
            previewHeader.Children.Add(copyExcerpt);
            previewHeader.Children.Add(new TextBlock
            {
                Text = "Sanitized log excerpt preview (not sent in URL)",
                Foreground = Pal.Text,
                VerticalAlignment = VerticalAlignment.Center
            });
            previewPanel.Children.Add(previewHeader);
            var excerptBox = new TextBox
            {
                Text = localExcerpt.Length == 0 ? "No log files were found." : localExcerpt,
                Height = 140,
                AcceptsReturn = true,
                TextWrapping = TextWrapping.NoWrap,
                HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
                VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
                Background = Pal.Input,
                Foreground = Pal.Text,
                CaretBrush = Brushes.White,
                BorderBrush = Pal.Line,
                BorderThickness = new Thickness(1),
                Padding = new Thickness(8),
                FontFamily = new FontFamily("Consolas"),
                FontSize = 11.5
            };
            previewPanel.Children.Add(excerptBox);
            fields.Children.Add(previewPanel);

            includeLogs.Checked += delegate { previewPanel.Visibility = Visibility.Visible; };
            includeLogs.Unchecked += delegate { previewPanel.Visibility = Visibility.Collapsed; };
            copyExcerpt.Click += delegate
            {
                try
                {
                    Clipboard.SetText(excerptBox.Text ?? "");
                    copyExcerpt.Content = "Copied!";
                }
                catch (Exception ex) { Message("Could not copy log excerpt: " + ex.Message); }
            };

            open.Click += delegate
            {
                string titleText = title.Text.Trim();
                string explanationText = explanation.Text.Trim();
                if (titleText.Length == 0)
                {
                    Message("Add a short title for the issue first.");
                    title.Focus();
                    return;
                }
                if (explanationText.Length == 0)
                {
                    Message("Please explain what happened so we can understand the report.");
                    explanation.Focus();
                    return;
                }

                var body = new StringBuilder();
                body.AppendLine("### What happened");
                body.AppendLine(explanationText);
                body.AppendLine();
                body.AppendLine("### Launcher and build");
                body.AppendLine("Launcher version: " + _localVersion);
                body.AppendLine("Launcher build: " + BuildBadge());
                body.AppendLine("Active runtime: " + ("Kestrel " + Brand.Version));
                string engineBuild = "Not available";
                try
                {
                    var engineInfo = FileVersionInfo.GetVersionInfo(_appExe);
                    engineBuild = string.IsNullOrWhiteSpace(engineInfo.ProductVersion) ? engineInfo.FileVersion : engineInfo.ProductVersion;
                }
                catch { }
                body.AppendLine("Engine build: " + engineBuild);
                body.AppendLine();
                body.AppendLine("### FPS");
                body.AppendLine(string.IsNullOrWhiteSpace(fps.Text) ? "Not provided / not recorded." : fps.Text.Trim());
                body.AppendLine();
                body.AppendLine("### Error codes detected from logs");
                body.AppendLine(FindIssueErrorCodes(logs));

                string logZip = null;
                if (includeLogs.IsChecked == true)
                {
                    logZip = CreateIssueLogZip();
                    body.AppendLine();
                    body.AppendLine("### Logs");
                    body.AppendLine(logZip == null
                        ? "_Paste your reviewed log excerpt from Kestrel Launcher here, or attach a ZIP using 'Zip logs for a report'._"
                        : "_A sanitized log ZIP was created in Kestrel's logs folder. Drag and drop it here, or paste your reviewed log excerpt from the launcher preview._");
                }

                string encodedTitle = Uri.EscapeDataString(titleText);
                string encodedBody = Uri.EscapeDataString(body.ToString());
                if (encodedTitle.Length + encodedBody.Length + 100 > 7000)
                {
                    Message("This report is too long to open as a GitHub draft. Shorten the explanation, then try again.");
                    return;
                }
                string url = "https://github.com/" + Brand.Repo + "/issues/new?title=" + encodedTitle + "&body=" + encodedBody;
                try
                {
                    Process.Start(new ProcessStartInfo(url) { UseShellExecute = true });
                    if (logZip != null) OpenExplorer(System.IO.Path.GetDirectoryName(logZip));
                    dialog.Close();
                }
                catch (Exception ex) { Message("Could not open the GitHub issue draft: " + ex.Message); }
            };

            dialog.Content = root;
            dialog.ShowDialog();
        }

        // ---------------------------------------------------------------- GitHub auto-updater

        internal static void ConfigureSuperResolution(System.Collections.Specialized.StringDictionary env, string mode, string quality)
        {
            env.Remove("KESTREL_SR");
            env.Remove("KESTREL_XESS_QUALITY");
            if (mode != "xess" && mode != "optiscaler") return;
            // Keep the existing FidelityFX resource bridge and fallback context.
            env["LARP_UPSCALER"] = "fsr";
            env["KESTREL_SR"] = mode;
            string[] modes = { "ultra performance", "performance", "balanced", "quality", "ultra quality", "", "native" };
            int index = Array.IndexOf(modes, quality);
            if (index < 0 || index == 5) index = 3;
            env["KESTREL_XESS_QUALITY"] = (100 + index).ToString(System.Globalization.CultureInfo.InvariantCulture);
            env["LARP_UPSCALER_SCALE"] = UpscalerScaleValue(modes[index]);
        }

        private void ConfigureRendering(System.Collections.Specialized.StringDictionary env)
        {
            string quality = Get("upscaler_mode");
            env.Remove("LARP_UPSCALER_SCALE");
            if (!string.IsNullOrEmpty(quality) && quality != Opts.InGame)
                env["LARP_UPSCALER_SCALE"] = UpscalerScaleValue(quality);
            ConfigureSuperResolution(env, Get("upscaler"), quality);
            ConfigureNative(env, Get("upscaler"));
            if ((Get("upscaler") == "off" || Get("upscaler") == "game") && Get("title_taa") == "on")
                env["KESTREL_TITLE_TAA"] = "2";
            string count = Get("frame_generation");
            bool off = count == "off" || Get("upscaler") == "off" || Get("upscaler") == "game";
            env.Remove("LARP_FRAME_GENERATOR");
            env.Remove("LARP_FRAME_GENERATION");
            env.Remove("LARP_NO_FRAME_GEN");
            env["LARP_FG_HUDLESS"] = !off && Get("hudless_fg") == "1" ? "1" : "0";
            if (off) {
                env["LARP_FRAME_GENERATION"] = "off";
                env["LARP_NO_FRAME_GEN"] = "1";
            } else {
                if (count != Opts.InGame) env["LARP_FRAME_GENERATION"] = count;
                if (Get("frame_generator") != Opts.InGame) env["LARP_FRAME_GENERATOR"] = Get("frame_generator");
            }
        }

        internal static void ConfigureHdr(System.Collections.Specialized.StringDictionary env, bool enabled, string paper, string peak)
        {
            foreach (string prefix in new[] { "LARP_HDR", "DARNER_HDR" })
            {
                env.Remove(prefix);
                env.Remove(prefix + "_PAPER_WHITE");
                env.Remove(prefix + "_MAX_NITS");
            }
            if (!enabled) return;
            env["LARP_HDR"] = "1";
            int n;
            if (int.TryParse(paper, out n) && n >= 80 && n <= 500)
                env["LARP_HDR_PAPER_WHITE"] = n.ToString(System.Globalization.CultureInfo.InvariantCulture);
            if (int.TryParse(peak, out n) && n >= 200 && n <= 10000)
                env["LARP_HDR_MAX_NITS"] = n.ToString(System.Globalization.CultureInfo.InvariantCulture);
        }

        internal static void ConfigureNative(System.Collections.Specialized.StringDictionary env, string mode)
        {
            env.Remove("KESTREL_TITLE_SCALE");
            env.Remove("KESTREL_TITLE_TAA");
            if (mode != "off" && mode != "game") return;
            env["LARP_UPSCALER"] = "off";
            env["LARP_UPSCALER_SCALE"] = mode == "game" ? "0.6667" : "1.0";
            env["KESTREL_TITLE_SCALE"] = mode == "game" ? "2/3" : "1/1";
            env["LARP_FRAME_GENERATION"] = "off";
            env["LARP_NO_FRAME_GEN"] = "1";
            env["LARP_NEURAL"] = "off";
        }

        private static string UpscalerScaleValue(string mode)
        {
            string m = (mode ?? "").Trim().ToLowerInvariant();
            if (m == "native") return "1.0";
            if (m == "ultra quality") return "0.77";
            if (m == "quality") return "0.6667";
            if (m == "balanced") return "0.58";
            if (m == "performance") return "0.5";
            if (m == "ultra performance") return "0.3333";
            return mode;
        }

        private string ReadLocalVersion()
        {
            try
            {
                string vf = System.IO.Path.Combine(_appDir, ".kestrel-version");
                if (File.Exists(vf))
                {
                    string txt = File.ReadAllText(vf).Trim();
                    if (!string.IsNullOrEmpty(txt)) return txt;
                }
            }
            catch { }
            return Brand.Version;
        }

        private void CleanupPendingUpdateDir()
        {
            string updDir = System.IO.Path.Combine(_appDir, ".update");
            if (!Directory.Exists(updDir)) return;
            System.Threading.ThreadPool.QueueUserWorkItem(delegate
            {
                // Give the installer time to finish exiting before removing .update\.
                for (int i = 0; i < 40; i++)
                {
                    System.Threading.Thread.Sleep(500);
                    try
                    {
                        if (Directory.Exists(updDir)) Directory.Delete(updDir, true);
                        return;
                    }
                    catch { }
                }
            });
        }

        private static bool IsNewerVersion(string remoteTag, string localTag)
        {
            string r = (remoteTag ?? "").Trim();
            string l = (localTag ?? "").Trim();
            if (string.IsNullOrEmpty(r)) return false;
            if (string.Equals(r, l, StringComparison.OrdinalIgnoreCase)) return false;

            string rn = r.TrimStart('v', 'V');
            string ln = l.TrimStart('v', 'V');
            if (string.Equals(rn, ln, StringComparison.OrdinalIgnoreCase)) return false;

            string[] rp = rn.Split(new[] { '.', '-', '_' }, StringSplitOptions.RemoveEmptyEntries);
            string[] lp = ln.Split(new[] { '.', '-', '_' }, StringSplitOptions.RemoveEmptyEntries);
            int max = Math.Max(rp.Length, lp.Length);
            bool anyNumeric = false;
            for (int i = 0; i < max; i++)
            {
                int rv = 0;
                int lv = 0;
                bool rOk = i < rp.Length && int.TryParse(rp[i], out rv);
                bool lOk = i < lp.Length && int.TryParse(lp[i], out lv);
                if (rOk && lOk)
                {
                    anyNumeric = true;
                    if (rv != lv) return rv > lv;
                }
                else if (i < rp.Length && rOk && i >= lp.Length)
                {
                    anyNumeric = true;
                    if (rv > 0) return true;
                }
                else if (i < lp.Length && lOk && i >= rp.Length)
                {
                    anyNumeric = true;
                    if (lv > 0) return false;
                }
                else
                {
                    return !anyNumeric;
                }
            }
            return !anyNumeric;
        }

        private static void EnsureTls12()
        {
            try
            {
                ServicePointManager.SecurityProtocol = (SecurityProtocolType)3072;
            }
            catch { }
        }

        private void SetUpdateUi(string text, Brush brush, FontFamily font)
        {
            if (_updateLink == null) return;
            _updateLink.Text = text;
            _updateLink.Foreground = brush;
            _updateLink.FontFamily = font ?? Pal.Ui;
        }

        private void CheckForUpdatesAsync(bool manual)
        {
            if (_updateChecking || _updateDownloading) return;
            _updateChecking = true;
            if (manual) SetUpdateUi("Checking for updates...", Pal.Muted, Pal.Ui);

            System.Threading.ThreadPool.QueueUserWorkItem(delegate
            {
                string tag = null;
                string url = null;
                string err = null;
                try
                {
                    EnsureTls12();
                    var req = (HttpWebRequest)WebRequest.Create("https://api.github.com/repos/" + Brand.Repo + "/releases/latest");
                    req.UserAgent = "Kestrel-Launcher";
                    req.Accept = "application/vnd.github+json";
                    req.Timeout = 10000;
                    req.ReadWriteTimeout = 10000;
                    using (var resp = (HttpWebResponse)req.GetResponse())
                    using (var sr = new StreamReader(resp.GetResponseStream(), Encoding.UTF8))
                    {
                        string json = sr.ReadToEnd();
                        var tagMatch = Regex.Match(json, "\"tag_name\"\\s*:\\s*\"([^\"]+)\"");
                        if (tagMatch.Success) tag = tagMatch.Groups[1].Value;

                        var urlMatches = Regex.Matches(json, "\"browser_download_url\"\\s*:\\s*\"([^\"]+)\"");
                        foreach (Match m in urlMatches)
                        {
                            string candidate = m.Groups[1].Value.Replace("\\/", "/");
                            if (candidate == "https://github.com/" + Brand.Repo + "/releases/download/" + tag + "/" + Brand.AssetName)
                            {
                                url = candidate;
                                break;
                            }
                        }
                    }
                }
                catch (Exception ex)
                {
                    err = ex.Message;
                }

                Dispatcher.BeginInvoke(new Action(delegate
                {
                    _updateChecking = false;
                    if (!string.IsNullOrEmpty(tag) && string.IsNullOrEmpty(url) && string.IsNullOrEmpty(err))
                    {
                        _latestTag = null;
                        _latestUrl = null;
                        SetUpdateUi(IsNewerVersion(tag, _localVersion) ? "Installer pending · Retry" : "No newer installer", Pal.Muted, Pal.Ui);
                        return;
                    }
                    if (!string.IsNullOrEmpty(err) || string.IsNullOrEmpty(tag) || string.IsNullOrEmpty(url))
                    {
                        if (manual)
                        {
                            SetUpdateUi("Update check failed", Pal.Amber, Pal.Ui);
                            Message("Could not check GitHub for updates.\n\n" + (err ?? "No release asset found at github.com/" + Brand.Repo));
                        }
                        return;
                    }

                    if (IsNewerVersion(tag, _localVersion))
                    {
                        _latestTag = tag;
                        _latestUrl = url;
                        SetUpdateUi("Update to " + tag, Pal.Green, Pal.Semi);
                    }
                    else
                    {
                        _latestTag = null;
                        _latestUrl = null;
                        SetUpdateUi(manual ? "Up to date (" + _localVersion + ")" : "Check for updates", Pal.Muted, Pal.Ui);
                    }
                }));
            });
        }

        private void OnUpdateLinkClicked()
        {
            if (_updateDownloading || _updateChecking) return;
            if (!string.IsNullOrEmpty(_latestUrl) && !string.IsNullOrEmpty(_latestTag))
            {
                StartUpdateDownload(_latestTag, _latestUrl);
            }
            else
            {
                CheckForUpdatesAsync(true);
            }
        }

        private bool IsEngineRunning()
        {
            try
            {
                if (_running != null && !_running.HasExited) return true;
            }
            catch { }
            try
            {
                string name = System.IO.Path.GetFileNameWithoutExtension(Brand.Exe);
                if (Process.GetProcessesByName(name).Length > 0) return true;
            }
            catch { }
            return false;
        }

        private void StartUpdateDownload(string tag, string url)
        {
            if (IsEngineRunning())
            {
                Message("Close the game before updating, then click Update again.");
                return;
            }

            var confirm = MessageBox.Show(this,
                "Download and install Kestrel " + tag + " from GitHub?\n\nYour game path, saves, shader caches, and settings will be kept.",
                Brand.Name + " — Update", MessageBoxButton.YesNo, MessageBoxImage.Question);
            if (confirm != MessageBoxResult.Yes) return;

            _updateDownloading = true;
            SetUpdateUi("Downloading " + tag + "...", Pal.Amber, Pal.Semi);
            ShowStatus("Downloading update " + tag + " from GitHub...", Pal.Amber);

            string updDir = System.IO.Path.Combine(_appDir, ".update");
            string partPath = System.IO.Path.Combine(updDir, Brand.AssetName + ".part");
            string exePath = System.IO.Path.Combine(updDir, Brand.AssetName);

            try
            {
                Directory.CreateDirectory(updDir);
                if (File.Exists(partPath)) File.Delete(partPath);
                if (File.Exists(exePath)) File.Delete(exePath);
            }
            catch (Exception ex)
            {
                _updateDownloading = false;
                SetUpdateUi("Update to " + tag, Pal.Green, Pal.Semi);
                Message("Could not prepare update folder:\n" + ex.Message);
                return;
            }

            EnsureTls12();
            var wc = new WebClient();
            wc.Headers.Add("User-Agent", "Kestrel-Launcher");
            int lastPct = -1;

            wc.DownloadProgressChanged += delegate(object s, DownloadProgressChangedEventArgs e)
            {
                int pct = e.ProgressPercentage;
                if (pct == lastPct) return;
                lastPct = pct;
                double gotMb = e.BytesReceived / (1024.0 * 1024.0);
                double totMb = e.TotalBytesToReceive / (1024.0 * 1024.0);
                string label = totMb > 0.1
                    ? string.Format("Downloading {0}% ({1:0.0}/{2:0.0} MB)", pct, gotMb, totMb)
                    : string.Format("Downloading {0}%...", pct);
                Dispatcher.BeginInvoke(new Action(delegate
                {
                    SetUpdateUi("Updating " + pct + "%...", Pal.Amber, Pal.Semi);
                    ShowStatus(label, Pal.Amber);
                }));
            };

            wc.DownloadFileCompleted += delegate(object s, System.ComponentModel.AsyncCompletedEventArgs e)
            {
                wc.Dispose();
                Dispatcher.BeginInvoke(new Action(delegate
                {
                    if (e.Error != null || e.Cancelled)
                    {
                        _updateDownloading = false;
                        try { if (File.Exists(partPath)) File.Delete(partPath); } catch { }
                        SetUpdateUi("Update to " + tag, Pal.Green, Pal.Semi);
                        ShowStatus("Update download failed", Pal.Red);
                        Message("Update download failed:\n" + (e.Error != null ? e.Error.Message : "Cancelled"));
                        return;
                    }

                    try
                    {
                        if (File.Exists(exePath)) File.Delete(exePath);
                        File.Move(partPath, exePath);
                        SaveSettings();

                        // The options of tools\kestrel-setup.iss: install over this folder, then open the launcher.
                        string args = "/SILENT /NORESTART /RELAUNCH=1 /DIR=\"" + _appDir + "\"";
                        Process.Start(new ProcessStartInfo
                        {
                            FileName = exePath,
                            Arguments = args,
                            WorkingDirectory = updDir,
                            UseShellExecute = false
                        });
                        Application.Current.Shutdown();
                    }
                    catch (Exception ex)
                    {
                        _updateDownloading = false;
                        SetUpdateUi("Update to " + tag, Pal.Green, Pal.Semi);
                        ShowStatus("Update failed to start", Pal.Red);
                        Message("Could not launch updater:\n" + ex.Message);
                    }
                }));
            };

            try
            {
                wc.DownloadFileAsync(new Uri(url), partPath);
            }
            catch (Exception ex)
            {
                wc.Dispose();
                _updateDownloading = false;
                SetUpdateUi("Update to " + tag, Pal.Green, Pal.Semi);
                Message("Could not start update download:\n" + ex.Message);
            }
        }
    }
}

