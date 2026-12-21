using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Net;
using System.Security.Cryptography;
using System.Windows.Forms;
using System.Reflection;

[assembly: AssemblyTitle("Kestrel · Optional KXR setup")]
[assembly: AssemblyProduct("Kestrel")]
[assembly: AssemblyCompany("AGVibecoder")]
[assembly: AssemblyVersion("3.7.5.0")]
[assembly: AssemblyFileVersion("3.7.5.0")]

namespace Kestrel {
    // Older launchers pass /SILENT and their own /DIR. This offer never forwards them.
    internal sealed class KxrOffer : Form {
        public const string Release = "https://github.com/AGVibecoder/KXR/releases/tag/v1.1";
        public const string Download = "https://github.com/AGVibecoder/KXR/releases/download/v1.1/KXR-1.1-Setup.exe";
        const string Pin = "C209CA73A9B9A86903D0057E9F9C0E98D1895344A2DA917E4787D2A3CF5269D4";
        readonly Button accept = new Button { Text = "Download KXR", Width = 165, Height = 38 };
        readonly Button decline = new Button { Text = "Keep Kestrel", Width = 145, Height = 38 };
        readonly Label status = new Label { AutoSize = true, MaximumSize = new Size(506, 0) };
        readonly ProgressBar progress = new ProgressBar { Width = 506, Height = 8, Visible = false };
        WebClient web;
        string folder, file;
        bool ready;
        [STAThread]
        static void Main() {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            Application.Run(new KxrOffer());
        }
        public KxrOffer() {
            Text = "Kestrel 3.7.5";
            Font = new Font("Segoe UI", 10);
            FormBorderStyle = FormBorderStyle.FixedDialog;
            AutoScaleMode = AutoScaleMode.Dpi;
            MaximizeBox = false;
            MinimizeBox = true;
            StartPosition = FormStartPosition.CenterScreen;
            AutoSize = true;
            AutoSizeMode = AutoSizeMode.GrowAndShrink;
            BackColor = Color.FromArgb(21, 17, 26);
            ForeColor = Color.WhiteSmoke;
            Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath);
            var box = new FlowLayoutPanel { AutoSize = true, FlowDirection = FlowDirection.TopDown, WrapContents = false, Padding = new Padding(21) };
            box.Controls.Add(new Label { AutoSize = true, Font = new Font("Segoe UI", 19, FontStyle.Bold), Text = "Try KXR 1.1?", ForeColor = Color.FromArgb(255,154,99) });
            box.Controls.Add(new Label {AutoSize = true, MaximumSize = new Size(506,0), Margin = new Padding(3,10,3,14),
                Text = "KXR is an optional prerelease with pipeline preparation, variable frame generation and cache storage controls.\n\nKestrel stays installed. Use a separate folder for KXR and choose your game folder during setup. Import saves only if you want to. KXR builds its own cache." });
            var link = new LinkLabel { AutoSize = true, Text = "Read the KXR release notes on GitHub", LinkColor = Color.PeachPuff, ActiveLinkColor = Color.White };
            link.LinkClicked += delegate { try { Process.Start(new ProcessStartInfo(Release) {UseShellExecute=true}); } catch { status.Text = Release; } };
            box.Controls.Add(link);
            status.Margin = new Padding(3,16,3,6);
            status.Text = "655 MiB download. Nothing is installed automatically.";
            box.Controls.Add(status);
            box.Controls.Add(progress);
            var buttons = new FlowLayoutPanel { AutoSize = true, WrapContents = false, Margin = new Padding(0,12,0,0) };
            decline.BackColor = Color.FromArgb(53,45,62);
            accept.BackColor = Color.FromArgb(255,134,88);
            accept.ForeColor = Color.Black;
            accept.FlatStyle = decline.FlatStyle = FlatStyle.Flat;
            accept.FlatAppearance.BorderSize = decline.FlatAppearance.BorderSize = 0;
            buttons.Controls.Add(decline);
            buttons.Controls.Add(accept);
            box.Controls.Add(buttons);
            Controls.Add(box);
            CancelButton = decline;
            Shown += delegate { decline.Focus(); };
            decline.Click += delegate { Close(); };
            accept.Click += delegate { if (ready) OpenSetup(); else BeginDownload(); };
            FormClosing += delegate(object sender, FormClosingEventArgs e) {
                if (web != null) { e.Cancel = true; web.CancelAsync(); return; }
                Clean();
            };
        }
        public static bool Valid(string path) {
            using(var f = File.OpenRead(path))
            using(var sha = SHA256.Create())
                return BitConverter.ToString(sha.ComputeHash(f)).Replace("-","") == Pin;
        }
        void Clean() {
            if (folder == null) return;
            try { if (file != null) File.Delete(file); Directory.Delete(folder, false); } catch { }
            folder = file = null;
        }
        void Fail() {
            if (web != null) { web.Dispose(); web = null; }
            Clean();
            progress.Visible = ready = false;
            accept.Enabled = true;
            accept.Text = "Retry download";
            decline.Text = "Keep Kestrel";
            status.Text = "Setup could not be downloaded, verified or opened. Try again or use the GitHub link above.";
        }
        void BeginDownload() {
            try {
                folder = Path.Combine(Path.GetTempPath(), "KXR-" + Guid.NewGuid().ToString("N"));
                Directory.CreateDirectory(folder);
                file = Path.Combine(folder,"KXR-1.1-Setup.exe");
                accept.Enabled = false;
                decline.Text = "Cancel";
                status.Text = "Downloading KXR from GitHub…";
                progress.Visible = true;
                progress.Value = 0;
                ServicePointManager.SecurityProtocol = SecurityProtocolType.Tls12;
                web = new WebClient();
                web.Headers.Add("User-Agent","Kestrel-KXR-Offer");
                web.DownloadProgressChanged += delegate(object sender, DownloadProgressChangedEventArgs e) {
                    progress.Value = Math.Max(0,Math.Min(100,e.ProgressPercentage));
                    status.Text = "Downloading KXR   " + (e.BytesReceived/1048576) + " / 655 MiB";
                };
                web.DownloadFileCompleted += delegate(object sender, System.ComponentModel.AsyncCompletedEventArgs e) {
                    web.Dispose();
                    web = null;
                    if (e.Cancelled) { Close(); return; }
                    if (e.Error != null) { Fail(); return; }
                    try {
                        if (!Valid(file)) { Fail(); return; }
                        ready = accept.Enabled = true;
                        accept.Text = "Open KXR Setup";
                        decline.Text = "Keep Kestrel";
                        status.Text = "Download verified. Keep the separate KXR folder in setup.";
                    } catch { Fail(); }
                };
                web.DownloadFileAsync(new Uri(Download), file);
            } catch { Fail(); }
        }
        void OpenSetup() {
            try {
                using (var locked = File.Open(file, FileMode.Open, FileAccess.Read, FileShare.Read)) {
                    if (!Valid(file)) { Fail(); return; }
                    var proc = Process.Start(new ProcessStartInfo(file) { UseShellExecute=false, WorkingDirectory=folder });
                    if (proc == null) { Fail(); return; }
                    Hide();
                    proc.WaitForExit();
                    proc.Dispose();
                }
                Close();
            } catch { Show(); Fail(); }
        }
    }
}
