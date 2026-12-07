// Kestrel one-click installer (C# 5 / .NET Framework 4.5+ WPF).
// Extracts the embedded payload appended to this executable, creates shortcuts,
// and opens Kestrel Launcher directly on the Setup page.
using System;
using System.Diagnostics;
using System.IO;
using System.IO.Compression;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Shapes;
using System.Windows.Shell;
using Path = System.Windows.Shapes.Path;
using WinForms = System.Windows.Forms;

namespace KestrelInstaller
{
    public class Program
    {
        [STAThread]
        public static int Main(string[] args)
        {
            if (args != null && args.Length >= 2 && string.Equals(args[0], "--extract", StringComparison.OrdinalIgnoreCase))
            {
                try
                {
                    Payload.ExtractTo(args[1], null);
                    return 0;
                }
                catch (Exception ex)
                {
                    Console.Error.WriteLine(ex.Message);
                    return 1;
                }
            }
            var app = new Application();
            app.ShutdownMode = ShutdownMode.OnMainWindowClose;
            app.Run(new InstallerWindow());
            return 0;
        }
    }

    internal sealed class SubStream : Stream
    {
        private readonly Stream _inner;
        private readonly long _start;
        private readonly long _length;
        private long _pos;

        public SubStream(Stream inner, long start, long length)
        {
            _inner = inner;
            _start = start;
            _length = length;
            _inner.Seek(_start, SeekOrigin.Begin);
        }

        public override bool CanRead { get { return true; } }
        public override bool CanSeek { get { return true; } }
        public override bool CanWrite { get { return false; } }
        public override long Length { get { return _length; } }
        public override long Position
        {
            get { return _pos; }
            set { Seek(value, SeekOrigin.Begin); }
        }

        public override int Read(byte[] buffer, int offset, int count)
        {
            long rem = _length - _pos;
            if (rem <= 0) return 0;
            if (count > rem) count = (int)rem;
            _inner.Seek(_start + _pos, SeekOrigin.Begin);
            int n = _inner.Read(buffer, offset, count);
            _pos += n;
            return n;
        }

        public override long Seek(long offset, SeekOrigin origin)
        {
            long target = origin == SeekOrigin.Begin ? offset
                : origin == SeekOrigin.Current ? _pos + offset
                : _length + offset;
            if (target < 0) target = 0;
            if (target > _length) target = _length;
            _pos = target;
            _inner.Seek(_start + _pos, SeekOrigin.Begin);
            return _pos;
        }

        public override void Flush() { }
        public override void SetLength(long value) { throw new NotSupportedException(); }
        public override void Write(byte[] buffer, int offset, int count) { throw new NotSupportedException(); }
    }

    internal static class Payload
    {
        private static readonly byte[] Magic = Encoding.ASCII.GetBytes("KSTLZIP1");

        public static void Locate(FileStream fs, out long offset, out long length)
        {
            if (fs.Length < 24) throw new InvalidDataException("Installer payload is missing.");
            fs.Seek(-24, SeekOrigin.End);
            byte[] tail = new byte[24];
            if (fs.Read(tail, 0, 24) != 24) throw new InvalidDataException("Could not read installer trailer.");
            for (int i = 0; i < 8; i++)
                if (tail[16 + i] != Magic[i]) throw new InvalidDataException("Installer payload trailer is invalid.");
            offset = BitConverter.ToInt64(tail, 0);
            length = BitConverter.ToInt64(tail, 8);
            if (offset <= 0 || length <= 0 || offset + length > fs.Length - 24)
                throw new InvalidDataException("Installer payload bounds are invalid.");
        }

        public static int ExtractTo(string targetDir, Action<int, int, string> progress)
        {
            Directory.CreateDirectory(targetDir);
            string fullRoot = System.IO.Path.GetFullPath(targetDir).TrimEnd('\\') + "\\";
            string self = Assembly.GetExecutingAssembly().Location;
            int extracted = 0;
            using (var fs = new FileStream(self, FileMode.Open, FileAccess.Read, FileShare.Read))
            {
                long offset, length;
                Locate(fs, out offset, out length);
                using (var sub = new SubStream(fs, offset, length))
                using (var zip = new ZipArchive(sub, ZipArchiveMode.Read))
                {
                    int total = zip.Entries.Count;
                    for (int i = 0; i < total; i++)
                    {
                        var entry = zip.Entries[i];
                        string rel = entry.FullName.Replace('/', '\\').TrimStart('\\');
                        if (rel.Length == 0) continue;
                        string dest = System.IO.Path.GetFullPath(System.IO.Path.Combine(targetDir, rel));
                        if (!dest.StartsWith(fullRoot, StringComparison.OrdinalIgnoreCase))
                            throw new InvalidDataException("Unsafe archive entry: " + entry.FullName);

                        if (rel.EndsWith("\\"))
                        {
                            Directory.CreateDirectory(dest);
                        }
                        else
                        {
                            string parent = System.IO.Path.GetDirectoryName(dest);
                            if (!string.IsNullOrEmpty(parent)) Directory.CreateDirectory(parent);
                            entry.ExtractToFile(dest, true);
                            extracted++;
                        }
                        if (progress != null) progress(i + 1, total, rel);
                    }
                }
            }
            Directory.CreateDirectory(System.IO.Path.Combine(targetDir, "cache"));
            Directory.CreateDirectory(System.IO.Path.Combine(targetDir, "data"));
            Directory.CreateDirectory(System.IO.Path.Combine(targetDir, "logs"));
            return extracted;
        }
    }

    internal static class Pal
    {
        public static readonly SolidColorBrush Bg = B("#09090C");
        public static readonly SolidColorBrush Panel = B("#131318");
        public static readonly SolidColorBrush RowHover = B("#1A1A21");
        public static readonly SolidColorBrush Line = B("#23232B");
        public static readonly SolidColorBrush Input = B("#0C0C10");
        public static readonly SolidColorBrush Text = B("#F4F4F5");
        public static readonly SolidColorBrush Muted = B("#A1A1AA");
        public static readonly SolidColorBrush Dim = B("#6B6B76");
        public static readonly SolidColorBrush Red = B("#E8304A");
        public static readonly SolidColorBrush RedHover = B("#F4475F");
        public static readonly SolidColorBrush Green = B("#4ADE80");
        public static readonly FontFamily Ui = new FontFamily("Segoe UI");
        public static readonly FontFamily Heavy = new FontFamily("Segoe UI Black");
        public static readonly FontFamily Semi = new FontFamily("Segoe UI Semibold");

        public static SolidColorBrush B(string hex)
        {
            var b = (SolidColorBrush)new BrushConverter().ConvertFrom(hex);
            b.Freeze();
            return b;
        }
    }

    public class InstallerWindow : Window
    {
        [DllImport("dwmapi.dll", PreserveSig = true)]
        private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attr, ref int value, int size);

        private TextBox _pathBox;
        private CheckBox _desktopChk;
        private CheckBox _startMenuChk;
        private CheckBox _launchChk;
        private Border _progressTrack;
        private Border _progressFill;
        private TextBlock _status;
        private TextBlock _detail;
        private Border _installBtn;
        private TextBlock _installLabel;
        private volatile bool _busy;
        private bool _done;
        private string _installedLauncher;

        public InstallerWindow()
        {
            Title = "Kestrel Setup";
            Width = 640;
            Height = 470;
            ResizeMode = ResizeMode.NoResize;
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
                CaptionHeight = 38,
                ResizeBorderThickness = new Thickness(0),
                GlassFrameThickness = new Thickness(0),
                CornerRadius = new CornerRadius(0),
                UseAeroCaptionButtons = false
            });

            Content = BuildUi();
            SourceInitialized += delegate
            {
                try
                {
                    IntPtr hwnd = new WindowInteropHelper(this).Handle;
                    int on = 1;
                    DwmSetWindowAttribute(hwnd, 20, ref on, sizeof(int));
                }
                catch { }
            };
        }

        private UIElement BuildUi()
        {
            var outer = new Border { BorderBrush = Pal.Line, BorderThickness = new Thickness(1), Background = Pal.Bg };
            var root = new Grid();
            root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(38) });
            root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });

            // Top bar
            var bar = new Grid();
            bar.Children.Add(new TextBlock
            {
                Text = "KESTREL INSTALLER",
                FontFamily = Pal.Semi,
                FontSize = 11.5,
                Foreground = Pal.Dim,
                Margin = new Thickness(20, 0, 0, 0),
                VerticalAlignment = VerticalAlignment.Center
            });
            var close = new Border
            {
                Width = 44,
                Height = 36,
                HorizontalAlignment = HorizontalAlignment.Right,
                Background = Brushes.Transparent,
                Cursor = Cursors.Hand,
                Child = new Path
                {
                    Data = Geometry.Parse("M 0,0 L 10,10 M 10,0 L 0,10"),
                    Stroke = Pal.Muted,
                    StrokeThickness = 1.2,
                    Width = 10,
                    Height = 10,
                    HorizontalAlignment = HorizontalAlignment.Center,
                    VerticalAlignment = VerticalAlignment.Center
                }
            };
            WindowChrome.SetIsHitTestVisibleInChrome(close, true);
            close.MouseEnter += delegate { close.Background = Pal.Red; };
            close.MouseLeave += delegate { close.Background = Brushes.Transparent; };
            close.MouseLeftButtonUp += delegate { if (!_busy) Close(); };
            bar.Children.Add(close);
            root.Children.Add(bar);

            var body = new StackPanel { Margin = new Thickness(36, 10, 36, 28) };
            Grid.SetRow(body, 1);

            // Header with logo
            var head = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 0, 0, 22) };
            var logo = LogoImage(58);
            if (logo != null)
            {
                logo.Margin = new Thickness(0, 0, 16, 0);
                head.Children.Add(logo);
            }
            var titles = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
            titles.Children.Add(new TextBlock
            {
                Text = "Install Kestrel",
                FontFamily = Pal.Heavy,
                FontSize = 28,
                Foreground = Pal.Text
            });
            titles.Children.Add(new TextBlock
            {
                Text = "Installs the launcher, runtime, D3D12 Agility SDK, replacement shaders, AMD FSR, and DLSS.",
                FontSize = 12.5,
                Foreground = Pal.Muted,
                TextWrapping = TextWrapping.Wrap,
                Margin = new Thickness(0, 2, 0, 0)
            });
            head.Children.Add(titles);
            body.Children.Add(head);

            // Install folder
            body.Children.Add(new TextBlock
            {
                Text = "Install folder",
                FontFamily = Pal.Semi,
                FontSize = 12.5,
                Foreground = Pal.Muted,
                Margin = new Thickness(0, 0, 0, 6)
            });
            string defaultDir = System.IO.Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Kestrel");
            var dirRow = new Grid { Margin = new Thickness(0, 0, 0, 18) };
            dirRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            dirRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            _pathBox = new TextBox
            {
                Text = defaultDir,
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
            dirRow.Children.Add(_pathBox);

            var browse = new Border
            {
                Height = 36,
                Padding = new Thickness(16, 0, 16, 0),
                Background = Pal.Panel,
                BorderBrush = Pal.Line,
                BorderThickness = new Thickness(0, 1, 1, 1),
                Cursor = Cursors.Hand,
                Child = new TextBlock { Text = "Browse", FontFamily = Pal.Semi, VerticalAlignment = VerticalAlignment.Center }
            };
            browse.MouseEnter += delegate { browse.Background = Pal.RowHover; };
            browse.MouseLeave += delegate { browse.Background = Pal.Panel; };
            browse.MouseLeftButtonUp += delegate
            {
                if (_busy) return;
                using (var dlg = new WinForms.FolderBrowserDialog())
                {
                    dlg.Description = "Choose where to install Kestrel";
                    string cur = _pathBox.Text.Trim().Trim('"');
                    if (Directory.Exists(cur)) dlg.SelectedPath = cur;
                    if (dlg.ShowDialog() == WinForms.DialogResult.OK)
                    {
                        string picked = dlg.SelectedPath;
                        if (!picked.EndsWith("Kestrel", StringComparison.OrdinalIgnoreCase))
                            picked = System.IO.Path.Combine(picked, "Kestrel");
                        _pathBox.Text = picked;
                    }
                }
            };
            Grid.SetColumn(browse, 1);
            dirRow.Children.Add(browse);
            body.Children.Add(dirRow);

            // Options
            _desktopChk = OptionCheck("Create Desktop shortcut", true);
            _startMenuChk = OptionCheck("Create Start Menu shortcut", true);
            _launchChk = OptionCheck("Open Kestrel Setup automatically after install", true);
            body.Children.Add(_desktopChk);
            body.Children.Add(_startMenuChk);
            body.Children.Add(_launchChk);

            // Progress area
            _progressTrack = new Border
            {
                Height = 8,
                Background = Pal.Input,
                BorderBrush = Pal.Line,
                BorderThickness = new Thickness(1),
                Margin = new Thickness(0, 22, 0, 8),
                ClipToBounds = true
            };
            _progressFill = new Border
            {
                Width = 0,
                HorizontalAlignment = HorizontalAlignment.Left,
                Background = Pal.Red
            };
            _progressTrack.Child = _progressFill;
            body.Children.Add(_progressTrack);

            _status = new TextBlock
            {
                Text = "Ready to install. After installing, point Setup at game_scarlett_master.exe and click Use recommended.",
                FontFamily = Pal.Semi,
                FontSize = 12.5,
                Foreground = Pal.Muted,
                TextWrapping = TextWrapping.Wrap
            };
            _detail = new TextBlock
            {
                Text = "",
                FontSize = 11.5,
                Foreground = Pal.Dim,
                TextTrimming = TextTrimming.CharacterEllipsis,
                Margin = new Thickness(0, 3, 0, 0),
                Height = 18
            };
            body.Children.Add(_status);
            body.Children.Add(_detail);

            // Bottom action row
            var footer = new Grid { Margin = new Thickness(0, 18, 0, 0) };
            _installLabel = new TextBlock
            {
                Text = "INSTALL",
                FontFamily = Pal.Heavy,
                FontSize = 15,
                Foreground = Brushes.White,
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center
            };
            _installBtn = new Border
            {
                MinWidth = 170,
                Height = 44,
                Padding = new Thickness(24, 0, 24, 0),
                Background = Pal.Red,
                Cursor = Cursors.Hand,
                HorizontalAlignment = HorizontalAlignment.Right,
                Child = _installLabel
            };
            _installBtn.MouseEnter += delegate { if (!_busy) _installBtn.Background = Pal.RedHover; };
            _installBtn.MouseLeave += delegate { if (!_busy) _installBtn.Background = Pal.Red; };
            _installBtn.MouseLeftButtonUp += delegate { OnInstallClick(); };
            footer.Children.Add(_installBtn);
            body.Children.Add(footer);

            root.Children.Add(body);
            outer.Child = root;
            return outer;
        }

        private CheckBox OptionCheck(string text, bool isChecked)
        {
            return new CheckBox
            {
                Content = text,
                IsChecked = isChecked,
                Foreground = Pal.Text,
                FontSize = 13,
                Margin = new Thickness(0, 0, 0, 8),
                Cursor = Cursors.Hand
            };
        }

        private static Image LogoImage(double size)
        {
            try
            {
                var s = typeof(InstallerWindow).Assembly.GetManifestResourceStream("logo.png");
                if (s == null) return null;
                var bmp = new BitmapImage();
                bmp.BeginInit();
                bmp.StreamSource = s;
                bmp.CacheOption = BitmapCacheOption.OnLoad;
                bmp.EndInit();
                bmp.Freeze();
                var img = new Image { Width = size, Height = size, Source = bmp };
                RenderOptions.SetBitmapScalingMode(img, BitmapScalingMode.HighQuality);
                return img;
            }
            catch { return null; }
        }

        private void OnInstallClick()
        {
            if (_busy) return;
            if (_done)
            {
                LaunchInstalled();
                Close();
                return;
            }

            string targetDir = _pathBox.Text.Trim().Trim('"');
            if (targetDir.Length == 0)
            {
                MessageBox.Show(this, "Choose an install folder first.", "Kestrel Setup", MessageBoxButton.OK, MessageBoxImage.Warning);
                return;
            }

            bool makeDesktop = _desktopChk.IsChecked == true;
            bool makeStart = _startMenuChk.IsChecked == true;
            bool autoLaunch = _launchChk.IsChecked == true;

            _busy = true;
            _pathBox.IsEnabled = false;
            _desktopChk.IsEnabled = false;
            _startMenuChk.IsEnabled = false;
            _launchChk.IsEnabled = false;
            _installBtn.Background = Pal.Panel;
            _installBtn.Cursor = Cursors.Arrow;
            _installLabel.Text = "INSTALLING...";
            _installLabel.Foreground = Pal.Muted;
            _status.Text = "Extracting files...";
            _status.Foreground = Pal.Text;

            ThreadPool.QueueUserWorkItem(delegate
            {
                try
                {
                    int count = Payload.ExtractTo(targetDir, delegate(int cur, int total, string file)
                    {
                        Dispatcher.BeginInvoke(new Action(delegate
                        {
                            double w = _progressTrack.ActualWidth;
                            if (w > 0 && total > 0) _progressFill.Width = w * cur / total;
                            _status.Text = "Installing... (" + cur + " / " + total + ")";
                            _detail.Text = file;
                        }));
                    });

                    string launcherExe = System.IO.Path.Combine(targetDir, "Kestrel Launcher.exe");
                    string ico = System.IO.Path.Combine(targetDir, "launcher.ico");
                    if (makeDesktop)
                    {
                        string desk = Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory);
                        CreateShortcut(System.IO.Path.Combine(desk, "Kestrel Launcher.lnk"), launcherExe, targetDir, ico);
                    }
                    if (makeStart)
                    {
                        string programs = Environment.GetFolderPath(Environment.SpecialFolder.Programs);
                        CreateShortcut(System.IO.Path.Combine(programs, "Kestrel Launcher.lnk"), launcherExe, targetDir, ico);
                    }

                    Dispatcher.BeginInvoke(new Action(delegate
                    {
                        _busy = false;
                        _done = true;
                        _installedLauncher = launcherExe;
                        _progressFill.Width = _progressTrack.ActualWidth;
                        _progressFill.Background = Pal.Green;
                        _status.Text = "Installed " + count + " files to " + targetDir;
                        _status.Foreground = Pal.Green;
                        _detail.Text = "Ready.";
                        _installBtn.Background = Pal.Red;
                        _installBtn.Cursor = Cursors.Hand;
                        _installLabel.Text = "LAUNCH SETUP";
                        _installLabel.Foreground = Brushes.White;
                        if (autoLaunch)
                        {
                            LaunchInstalled();
                            Close();
                        }
                    }));
                }
                catch (Exception ex)
                {
                    Dispatcher.BeginInvoke(new Action(delegate
                    {
                        _busy = false;
                        _pathBox.IsEnabled = true;
                        _desktopChk.IsEnabled = true;
                        _startMenuChk.IsEnabled = true;
                        _launchChk.IsEnabled = true;
                        _installBtn.Background = Pal.Red;
                        _installBtn.Cursor = Cursors.Hand;
                        _installLabel.Text = "RETRY";
                        _installLabel.Foreground = Brushes.White;
                        _status.Text = "Install failed: " + ex.Message;
                        _status.Foreground = Pal.Red;
                        _detail.Text = "";
                    }));
                }
            });
        }

        private void LaunchInstalled()
        {
            if (string.IsNullOrEmpty(_installedLauncher) || !File.Exists(_installedLauncher)) return;
            try
            {
                Process.Start(new ProcessStartInfo
                {
                    FileName = _installedLauncher,
                    WorkingDirectory = System.IO.Path.GetDirectoryName(_installedLauncher),
                    UseShellExecute = true
                });
            }
            catch { }
        }

        private static void CreateShortcut(string lnkPath, string targetExe, string workDir, string iconPath)
        {
            try
            {
                Type t = Type.GetTypeFromProgID("WScript.Shell");
                if (t == null) return;
                object shell = Activator.CreateInstance(t);
                object sc = t.InvokeMember("CreateShortcut", BindingFlags.InvokeMethod, null, shell, new object[] { lnkPath });
                Type st = sc.GetType();
                st.InvokeMember("TargetPath", BindingFlags.SetProperty, null, sc, new object[] { targetExe });
                st.InvokeMember("WorkingDirectory", BindingFlags.SetProperty, null, sc, new object[] { workDir });
                if (File.Exists(iconPath))
                    st.InvokeMember("IconLocation", BindingFlags.SetProperty, null, sc, new object[] { iconPath });
                st.InvokeMember("Save", BindingFlags.InvokeMethod, null, sc, null);
            }
            catch { }
        }
    }
}
