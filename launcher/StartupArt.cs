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
    StartupArt _loading;
    static bool Wide(string resolution){
        var m=Regex.Match(resolution??"",@"^(\d{3,5})\s*[x×]\s*(\d{3,5})$",RegexOptions.IgnoreCase);
        if(m.Success)return int.Parse(m.Groups[1].Value)*9>int.Parse(m.Groups[2].Value)*16;
        return SystemParameters.PrimaryScreenWidth*9>SystemParameters.PrimaryScreenHeight*16+1;
    }
    bool AutoHor(){
        if(!Wide(Get("resolution"))||Get("hor_plus")=="1")return false;
        _s["hor_plus"]="1";return true;
    }
    void StartArtwork(Process proc){
        try {
            var art=new StartupArt(Wide(Get("resolution")),proc.Id);
            _loading=art;
            art.Closed+=delegate{if(_loading==art)_loading=null;};
            art.Show();
        }catch(Exception){if(_loading!=null)_loading.Close();_loading=null;}
    }
    internal sealed class StartupArt:Window {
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
            WindowStyle=WindowStyle.None;ResizeMode=ResizeMode.NoResize;ShowActivated=false;ShowInTaskbar=false;
            WindowStartupLocation=WindowStartupLocation.Manual;Left=Top=0;Width=SystemParameters.PrimaryScreenWidth;Height=SystemParameters.PrimaryScreenHeight;
            Background=Brushes.Black;Topmost=true;
            var grid=new Grid{ClipToBounds=true};
            _picture.Source=Scene(_pictures[0]);grid.Children.Add(_picture);grid.Children.Add(_fade);
            grid.Children.Add(new Border{VerticalAlignment=VerticalAlignment.Bottom,Height=195,Background=new LinearGradientBrush(Pal.Col("#00060917"),Pal.Col("#EE060914"),90)});
            var footer=new DockPanel{Margin=new Thickness(52,0,52,36),VerticalAlignment=VerticalAlignment.Bottom};
            var skip=new TextBlock{Text="Show game  ›",Foreground=Pal.Text,FontSize=15,VerticalAlignment=VerticalAlignment.Center,Cursor=System.Windows.Input.Cursors.Hand,Padding=new Thickness(14)};
            skip.MouseLeftButtonUp+=delegate{Finish();};DockPanel.SetDock(skip,Dock.Right);footer.Children.Add(skip);
            var col=new StackPanel{VerticalAlignment=VerticalAlignment.Center};
            _caption.Text="Starting game";col.Children.Add(_caption);
            col.Children.Add(new Border{Width=78,Height=3,HorizontalAlignment=HorizontalAlignment.Left,Background=SunsetBrush(),Margin=new Thickness(0,10,0,0)});
            footer.Children.Add(col);grid.Children.Add(footer);Content=grid;
            KeyDown+=(s,e)=>{if(e.Key==System.Windows.Input.Key.Escape)Finish();};
            Loaded+=delegate{_clock.Start();_timer.Start();};
            Closed+=delegate{_timer.Stop();_clock.Stop();_picture.Source=null;_fade.Source=null;};
            _timer.Tick+=delegate{
                double t=_clock.Elapsed.TotalSeconds;
                uint front;GetWindowThreadProcessId(GetForegroundWindow(),out front);
                if(t>120||(t>1&&front!=0&&front!=_pid&&front!=_ownerPid)){Close();return;}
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
        internal static bool Ready(string line){
            return line.Contains("pipelines: every queued one is made, the title gets its input")||
                line.Contains("pipelines: no thread for their progress")||line.Contains("pipelines: the title's render phases are built")||
                line.Contains("pipelines: preload done, leaving");
        }
        public void Observe(string line){
            if(_ending)return;
            if(Ready(line)){Finish();return;}
            if(line.Contains("pipelines: those of the title"))_caption.Text="Preparing shaders and pipelines";
            if(line.Contains("being made)")){
                var m=Regex.Match(line,@"\((\d+) being made\)");
                int left;
                if(m.Success&&int.TryParse(m.Groups[1].Value,out left)&&left>0)
                    _caption.Text="Preparing pipelines    ·    "+left.ToString("N0")+" pending";
            }
        }
        void Finish(){
            if(_ending)return;_ending=true;_timer.Stop();
            var outFade=new System.Windows.Media.Animation.DoubleAnimation(1,0,TimeSpan.FromMilliseconds(350));
            outFade.Completed+=delegate{if(IsVisible)Close();};
            BeginAnimation(OpacityProperty,outFade);
        }
    }
 }
}
