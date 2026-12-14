using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;

namespace GameLauncher {
 public partial class LauncherWindow {
    StartupArt _loading, _hiddenLoading;
    void ReopenArtwork(){
        var art=_hiddenLoading;
        if(art==null||_loading!=null)return;
        if(_running==null||_running.HasExited||art.Expired){art.Close();return;}
        _hiddenLoading=null;
        art.Ended-=ClearHiddenArtwork;
        AttachArtwork(_running,art);
        UpdatePlayback();
        RefreshPlayButton();
    }
    void ClearHiddenArtwork(){
        _hiddenLoading=null;
        RefreshPlayButton();
    }
    bool _restoreAfterPlay, _restoreMaximized;
    static bool Wide(string resolution){
        var m=Regex.Match(resolution??"",@"^(\d{3,5})\s*[x×]\s*(\d{3,5})$",RegexOptions.IgnoreCase);
        if(m.Success)return int.Parse(m.Groups[1].Value)*9>int.Parse(m.Groups[2].Value)*16;
        return false;
    }
    bool ConfigureAspect(System.Collections.Specialized.StringDictionary env, string selected){
        string resolution = env["LARP_RESOLUTION"] ?? selected;
        if (resolution == "Title Default") {
            // Both console defaults are 16:9. A saved game resolution takes precedence.
            string ini = Path.Combine(_appDir, "data", "7952987A", "settings.ini");
            try {
                if (File.Exists(ini)) foreach (string line in File.ReadLines(ini)) {
                    var setting = line.Split(new[] { '=' }, 2);
                    if (setting.Length == 2 && setting[0].Trim().Equals("resolution", StringComparison.OrdinalIgnoreCase))
                        resolution = setting[1].Trim();
                }
            } catch (IOException) { } catch (UnauthorizedAccessException) { }
        }
        bool wide = Wide(resolution.Trim());
        env["LARP_HOR_PLUS"] = wide ? "1" : "0";
        return wide;
    }
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern bool SetProp(IntPtr hwnd,string key,IntPtr value);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr RemoveProp(IntPtr hwnd,string key);
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    void FocusLoadingGame(StartupArt art){
        var hwnd=new System.Windows.Interop.WindowInteropHelper(this).Handle;
        var proc=_running;
        if(_loading!=art||proc==null||GetForegroundWindow()!=hwnd)return;
        try{
            proc.Refresh();
            var game=proc.MainWindowHandle;
            if(game!=IntPtr.Zero&&game!=hwnd&&GetForegroundWindow()==hwnd)SetForegroundWindow(game);
        }catch(InvalidOperationException){}
    }
    void StartArtwork(Process proc, bool wideOutput){
        try{AttachArtwork(proc,new StartupArt(wideOutput,proc.Id));}
        catch(Exception){if(_loading!=null)_loading.Close();}
    }
    void AttachArtwork(Process proc,StartupArt art){
        // Keep the WebView attached to the same HWND throughout Play.
        var shell=(Grid)Content;
        var side=(DockPanel)_radio.Parent;
        var main=((DockPanel)side.Parent).Children.OfType<Viewbox>().Single();
        var buttons=shell.Children[1];
        bool maximized=WindowState==WindowState.Maximized;
        var bounds=maximized?RestoreBounds:new Rect(Left,Top,Width,Height);
        var hwnd=new System.Windows.Interop.WindowInteropHelper(this).Handle;
        try {
            art.Hidden=false;
            var home=(DockPanel)_musicControls.Parent;
            var controls=new Viewbox{StretchDirection=StretchDirection.DownOnly,HorizontalAlignment=HorizontalAlignment.Left};
            var strip=new Border{Child=controls,Height=56,VerticalAlignment=VerticalAlignment.Bottom,
                Margin=new Thickness(40,0,40,13),CornerRadius=new CornerRadius(17),Background=Pal.B("#D00B071A")};
            strip.PreviewMouseUp+=delegate{
                Dispatcher.BeginInvoke(DispatcherPriority.Background,new Action(delegate{
                    if(_loading!=art||GetForegroundWindow()!=hwnd||proc.HasExited)return;
                    proc.Refresh();
                    var game=proc.MainWindowHandle;
                    if(game!=IntPtr.Zero)SetForegroundWindow(game);
                }));
            };
            _loading=art;
            System.Windows.Input.KeyEventHandler showGame=(sender,e)=>{
                if(e.Key==System.Windows.Input.Key.Escape){e.Handled=true;art.ShowGame();}
            };
            PreviewKeyDown+=showGame;
            art.Ended+=delegate{
                PreviewKeyDown-=showGame;
                art.Actions.Children.Remove(strip);
                if(art.Hidden&&_running==proc&&!proc.HasExited){
                    _hiddenLoading=art;
                    art.Ended+=ClearHiddenArtwork;
                }else if(art.Hidden)art.Close();
                RemoveProp(hwnd,"Kestrel.AutoPlayer");
                Topmost=false;
                FocusLoadingGame(art);
                controls.Child=null;
                if(_musicControls.Parent==null)home.Children.Insert(0,_musicControls);
                _loading=null;
                ArrangeShell();
                if(_running!=null&&!proc.HasExited){
                    _restoreAfterPlay=true;_restoreMaximized=maximized;
                    WindowState=WindowState.Minimized;
                }
                shell.Children.Remove(art.Actions);
                shell.Children.Remove(art);
                buttons.Visibility=main.Visibility=Visibility.Visible;
                foreach(UIElement item in side.Children)item.Visibility=Visibility.Visible;
                side.VerticalAlignment=VerticalAlignment.Stretch;
                side.Margin=new Thickness(0);
                Left=bounds.Left;Top=bounds.Top;Width=bounds.Width;Height=bounds.Height;
                if(maximized && WindowState!=WindowState.Minimized)WindowState=WindowState.Maximized;
                UpdateLimits();
                RefreshPlayButton();
                UpdatePlayback();
            };
            MinWidth=MinHeight=0;
            _viewport.ScrollToHome();
            ArrangeShell();
            if(maximized)WindowState=WindowState.Normal;
            home.Children.Remove(_musicControls);
            controls.Child=_musicControls;
            art.Actions.Children.Add(strip);
            // The scroll viewer consumes clicks even when its content is collapsed.
            shell.Children.Add(art.Actions);
            shell.Children.Insert(0,art);
            buttons.Visibility=main.Visibility=Visibility.Collapsed;
            foreach(UIElement item in side.Children)if(item!=_radio)item.Visibility=Visibility.Collapsed;
            side.VerticalAlignment=VerticalAlignment.Bottom;
            side.Margin=new Thickness(0,0,48,155);
            Left=Top=0;Width=SystemParameters.PrimaryScreenWidth;Height=SystemParameters.PrimaryScreenHeight;
            Topmost=true;
            SetProp(hwnd,"Kestrel.AutoPlayer",new IntPtr(proc.Id));
        }catch(Exception){if(_loading!=null)_loading.Close();}
    }
    internal sealed class StartupArt:Grid {
        internal readonly Grid Actions=new Grid();
        public event Action Ended;
        internal bool Hidden;
        internal bool Expired {get{return _ending||_clock.Elapsed.TotalSeconds>=_revealAt;}}
        internal void ShowGame(){
            if(Hidden)return;
            if(Expired){Close();return;}
            // Retain the current progress and the original safety deadline while detached.
            Hidden=true;
            var detach=Ended;Ended=null;if(detach!=null)detach();
        }
        public void Close(){
            _ending=true;_timer.Stop();_clock.Stop();
            _picture.Source=null;_fade.Source=null;
            var ended=Ended;Ended=null;if(ended!=null)ended();
        }
        [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr handle,out uint pid);
        readonly int _pid,_ownerPid;
        readonly DispatcherTimer _timer=new DispatcherTimer{Interval=TimeSpan.FromMilliseconds(200)};
        readonly Stopwatch _clock=new Stopwatch();
        readonly TextBlock _caption=new TextBlock{Foreground=Brushes.White,FontFamily=Pal.Semi,FontSize=18};
        readonly string[] _pictures;
        readonly Image _picture=new Image{Stretch=Stretch.UniformToFill};
        readonly Image _fade=new Image{Stretch=Stretch.UniformToFill,Opacity=0};
        int _index;
        double _last;
        bool _ending;
        public StartupArt(bool wide,int pid){
            _pid=pid;_ownerPid=Process.GetCurrentProcess().Id;
            var suffix=wide?"_ultrawide.jpg":"_landscape.jpg";
            var random=new Random();
            _pictures=typeof(StartupArt).Assembly.GetManifestResourceNames().Where(x=>x.StartsWith("scene.")&&x.EndsWith(suffix)).OrderBy(x=>random.Next()).Select(x=>x.Substring(6)).ToArray();
            Background=Brushes.Black;ClipToBounds=true;
            var grid=this;
            _picture.Source=Scene(_pictures[0]);grid.Children.Add(_picture);grid.Children.Add(_fade);
            grid.Children.Add(new Border{VerticalAlignment=VerticalAlignment.Bottom,Height=195,Background=new LinearGradientBrush(Pal.Col("#00060917"),Pal.Col("#EE060914"),90)});
            var footer=new DockPanel{Margin=new Thickness(52,0,52,84),VerticalAlignment=VerticalAlignment.Bottom};
            var skip=new Button{Name="ShowGameButton",Content="Show game  ›",Foreground=Pal.Text,
                Background=Pal.B("#D00B071A"),BorderBrush=Pal.Line,FontSize=15,
                VerticalAlignment=VerticalAlignment.Center,Cursor=System.Windows.Input.Cursors.Hand,Padding=new Thickness(16,12,16,12)};
            skip.Click+=delegate{ShowGame();};DockPanel.SetDock(skip,Dock.Right);footer.Children.Add(skip);
            var col=new StackPanel{VerticalAlignment=VerticalAlignment.Center};
            _caption.Text="Starting game";col.Children.Add(_caption);
            col.Children.Add(new Border{Width=78,Height=3,HorizontalAlignment=HorizontalAlignment.Left,Background=SunsetBrush(),Margin=new Thickness(0,10,0,0)});
            footer.Children.Add(col);Actions.Children.Add(footer);
            Loaded+=delegate{if(!_ending){_clock.Start();_timer.Start();}};

            _timer.Tick+=delegate{
                double t=_clock.Elapsed.TotalSeconds;
                if(t>=_revealAt){Close();return;}
                if(_ending||Hidden)return;
                uint front;GetWindowThreadProcessId(GetForegroundWindow(),out front);
                // Keep the session and its Player permission alive across Alt+Tab.
                var window=Window.GetWindow(this);
                if(t>1&&front!=0&&window!=null){
                    bool ours=front==_pid||front==_ownerPid;
                    if(window.Topmost!=ours)window.Topmost=ours;
                    if(ours&&window.WindowState==WindowState.Minimized)window.WindowState=WindowState.Normal;
                    if(front==_ownerPid&&_starting&&MouseFree()&&t>=_focusAfter){
                        _focusAfter=t+1;
                        var owner=window as LauncherWindow;
                        if(owner!=null)owner.FocusLoadingGame(this);
                    }
                }
                if(t-_last<9)return;
                _last=t;
                try{
                    _index=(_index+1)%_pictures.Length;
                    _fade.Source=Scene(_pictures[_index]);
                    var blend=new System.Windows.Media.Animation.DoubleAnimation(0,1,TimeSpan.FromSeconds(1.25));
                    blend.Completed+=delegate{if(_ending)return;_picture.Source=_fade.Source;_fade.BeginAnimation(OpacityProperty,null);_fade.Source=null;};
                    _fade.BeginAnimation(OpacityProperty,blend);
                }catch(Exception){Finish();}
            };
        }
        bool _starting;
        double _focusAfter;
        // Only uncover the underlying game. Never release its pipeline gate or send input.
        // Allow slow first runs while the compiler is still reporting progress.
        double _revealAt=180;
        int _stage;
        void Advance(int stage,double seconds){
            if(stage<=_stage)return;
            _stage=stage;
            _revealAt=_clock.Elapsed.TotalSeconds+seconds;
        }
        static bool MouseFree(){
            return System.Windows.Input.Mouse.LeftButton==System.Windows.Input.MouseButtonState.Released;
        }
        internal static bool Ready(string line){
            return line.TrimEnd().EndsWith("kestrel startup: gameplay presented",StringComparison.Ordinal);
        }
        public void Observe(string line){
            if(_ending)return;
            if(line.Contains("kestrel startup: preparing graphics device"))_caption.Text="Preparing graphics device";
            if(line.Contains("kestrel startup: graphics device ready"))_caption.Text="Starting game";
            if(Ready(line)||line.Contains(" ERROR ")||line.Contains("panicked at")||
                line.Contains("frame_game_state_ingame_tick_q")&&line.Contains(" WARN ")||
                line.Contains("frame_render_phases_create")&&line.Contains(" WARN ")){Finish();return;}
            if(_stage==0&&(line.Contains("the title gets its input")||line.Contains("pipelines: no thread for their progress"))){
                Advance(1,45);
                _caption.Text="Starting Player    ·    Show game to choose an account";
                _starting=true;
            }
            if(line.Contains("kestrel startup: manual Player confirmation")){
                Close();return;
            }
            if(line.Contains("kestrel startup: confirming Player")||line.Contains("the title's render phases are built")){
                if(line.Contains("the title's render phases are built"))Advance(3,45);
                else Advance(2,120);
                _starting=false;_caption.Text="Loading the world";
            }
            const string prefix="kestrel preload: ";
            int pos=line.IndexOf(prefix,StringComparison.Ordinal);
            if(pos>=0&&_stage==0){
                _revealAt=_clock.Elapsed.TotalSeconds+180;
                _caption.Text=line.Substring(pos+prefix.Length).Trim();
            }
        }
        void Finish(){
            if(Hidden){Close();return;}
            if(_ending)return;_ending=true;
            _revealAt=_clock.Elapsed.TotalSeconds+1;
            var outFade=new System.Windows.Media.Animation.DoubleAnimation(1,0,TimeSpan.FromMilliseconds(350));
            outFade.Completed+=delegate{Close();};
            BeginAnimation(OpacityProperty,outFade);
        }
    }
 }
}
