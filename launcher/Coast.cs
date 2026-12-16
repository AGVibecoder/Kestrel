using System;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Shell;
namespace GameLauncher {
 public partial class LauncherWindow {
    static LinearGradientBrush SunsetBrush(){
        return new LinearGradientBrush(Pal.Col("#FFBB77"),Pal.Col("#FF739E"),0);
    }
    static TextBlock Heading(string s,double size){
        return new TextBlock{Text=s,FontFamily=Pal.Heavy,FontStyle=FontStyles.Italic,Foreground=Pal.Text,FontSize=size,VerticalAlignment=VerticalAlignment.Center};
    }
    Grid _back;
    ScrollViewer _viewport;
    void ArrangeShell(){
        if(_viewport==null)return;
        var panel=(DockPanel)_viewport.Content;
        panel.Width=Math.Max(_loading!=null?0:820+(_showSide?384:0),_viewport.ViewportWidth);
        panel.Height=Math.Max(_loading!=null?0:504,_viewport.ViewportHeight);
    }
    UIElement BuildShell(){
        var root=new Grid{ClipToBounds=true,Background=Brushes.Black};
        root.Children.Add(_photo);root.Children.Add(_next);
        var shade=new LinearGradientBrush(Pal.Col("#F30A0618"),Pal.Col("#05090618"),0);
        shade.GradientStops.Add(new GradientStop(Pal.Col("#780D081F"),0.4));
        root.Children.Add(new Border{Background=shade});
        _back=new Grid{Background=Pal.B("#B60B071C")};root.Children.Add(_back);
        var nav=new StackPanel{Orientation=Orientation.Horizontal,VerticalAlignment=VerticalAlignment.Top,Height=88,Margin=new Thickness(40,0,0,0)};
        WindowChrome.SetIsHitTestVisibleInChrome(nav,true);
        var logo=LogoImage(45);nav.Children.Add(logo);
        var brand=new StackPanel{VerticalAlignment=VerticalAlignment.Center,Margin=new Thickness(14,0,44,0)};
        brand.Children.Add(Heading("KESTREL",23));
        brand.Children.Add(new TextBlock{Text=Brand.Version,FontSize=11,FontFamily=Pal.Semi,Foreground=Pal.Text});
        nav.Children.Add(brand);
        foreach(string name in new[]{"Launcher","Settings","Builds","Setup","Tools"}){
            string key=name.ToLowerInvariant();
            var tab=new Border{CornerRadius=new CornerRadius(9),Tag=key,Padding=new Thickness(14,10,14,10),BorderThickness=new Thickness(0,0,0,3),Cursor=Cursors.Hand,Background=Brushes.Transparent,VerticalAlignment=VerticalAlignment.Center,Child=new TextBlock{Text=name,FontFamily=Pal.Semi,FontSize=15}};
            tab.MouseEnter+=delegate{tab.Background=Pal.B("#44221937");};tab.MouseLeave+=delegate{tab.Background=Brushes.Transparent;};
            tab.MouseLeftButtonUp+=delegate{
                Show(key=="launcher"?"play":key);
            };
            nav.Children.Add(tab);_navItems.Add(tab);
        }
        root.Children.Add(new Border{Height=115,VerticalAlignment=VerticalAlignment.Top,Background=new LinearGradientBrush(Pal.Col("#A6090617"),Pal.Col("#00090617"),90)});
        root.Children.Add(nav);
        _content=new Grid{Margin=new Thickness(40,87,40,82),ClipToBounds=true};
        RoundClip(_content,19);
        root.Children.Add(_content);
        root.Children.Add(MusicBar());
        AttachScenes(root);
        var shell=new Grid{Background=Pal.B("#120F1B")};
        var dock=new DockPanel();
        _viewport=new ScrollViewer{Content=dock,HorizontalScrollBarVisibility=ScrollBarVisibility.Auto,
            VerticalScrollBarVisibility=ScrollBarVisibility.Auto,FocusVisualStyle=null};
        _viewport.ScrollChanged+=delegate{ArrangeShell();};
        shell.Children.Add(_viewport);
        AttachRadio(dock);
        root.Width=1180;root.Height=720;
        dock.Children.Add(new Viewbox{Child=root,Stretch=Stretch.Uniform});
        shell.Children.Add(WindowButtons());
        return shell;
    }
    void Show(string page){
        if(page!="builds"&&page!="tools"&&page!="setup"&&Get("setup_done")!="1")page="setup";
        _page=page;
        var active=page=="play"?"launcher":page;
        Title=Brand.Name+"   /   "+(page=="builds"?"Builds":Brand.Version);
        foreach(var n in _navItems){
            bool on=(string)n.Tag==active;
            n.BorderBrush=on?(Brush)SunsetBrush():Brushes.Transparent;
            ((TextBlock)n.Child).Foreground=on?Pal.Text:Pal.B("#EBDFEF");
        }
        _back.Visibility=page=="play"?Visibility.Collapsed:Visibility.Visible;
        _content.Background=page=="play"?Brushes.Transparent:Pal.B("#B3120D24");
        _content.Children.Clear();_playButton=null;
        if(page=="play")_content.Children.Add(BuildPlay());
        else if(page=="builds")_content.Children.Add(BuildLibraryPage());
        else if(page=="settings")_content.Children.Add(BuildSettings());
        else if(page=="tools")_content.Children.Add(ToolsPage());
        else{_setupStep=0;_content.Children.Add(BuildSetup());}
    }
    UIElement ToolsPage(){
        var foot=new StackPanel{Margin=new Thickness(44,24,44,10)};
        foot.Children.Add(Heading("Kestrel tools",32));
        foot.Children.Add(RailLink("Install folder",delegate{OpenExplorer(_appDir);}));
        foot.Children.Add(RailLink("Import save",delegate{ImportSavesFromPicker();}));
        foot.Children.Add(RailLink("Play log",delegate{OpenLog();}));
        foot.Children.Add(RailLink("Zip logs for a report",delegate{RunZipLogs();}));
        foot.Children.Add(RailLink("Report a problem on GitHub",delegate{ShowIssueReport();}));
        foot.Children.Add(RailLink("Edit controls.ini",delegate{OpenInEditor(_controlsIni);}));
        foot.Children.Add(RailLink("All settings",delegate{_settingsTab="game";Show("settings");}));
        _versionBadge=BuildText(_localVersion+" · "+BuildBadge(),13,Pal.Muted);
        foot.Children.Add(_versionBadge);
        return foot;
    }
    UIElement BuildPlay(){
        var body=new StackPanel{VerticalAlignment=VerticalAlignment.Center,Margin=new Thickness(22,0,0,0),HorizontalAlignment=HorizontalAlignment.Left};
        _status=BuildText("",14,Pal.Green);_status.FontFamily=Pal.Semi;
        var statusRow=BuildRow(body);
        _status.MaxWidth=550;
        _status.TextWrapping=TextWrapping.NoWrap;
        _status.TextTrimming=TextTrimming.CharacterEllipsis;
        _status.VerticalAlignment=VerticalAlignment.Center;
        statusRow.Children.Add(_status);
        _reportButton=new Button{Content="Report issue on GitHub",Height=34,MinWidth=194,
            Margin=new Thickness(18,0,0,0),Padding=new Thickness(12,0,12,0),Cursor=Cursors.Hand};
        _reportButton.Click+=delegate{ShowIssueReport();};
        PaintReport(_reportButton,_launchFailed);
        statusRow.Children.Add(_reportButton);
        var title=new Image{Source=Scene("title.png"),Width=240,Height=184,Stretch=Stretch.Fill,HorizontalAlignment=HorizontalAlignment.Left};
        var silhouette=Geometry.Parse("M13,17 L73,17 83,40 99,40 109,17 227,17 227,179 167,179 167,146 105,146 91,179 Z");
        title.Clip=silhouette;
        body.Children.Add(title);
        var summary=Summary();
        var details=new System.Collections.Generic.List<string>();
        if(summary[0][1]!="Game default")details.Add(summary[0][1]);
        if(summary[2][1]!="Set in game")details.Add(summary[2][1]);
        if(summary[3][1]!="Set in game")details.Add("FG  "+summary[3][1]);
        body.Children.Add(BuildText(details.Count==0?"Using in-game graphics settings":string.Join("    ·    ",details),16,Pal.Text));
        var actions=BuildRow(body);actions.Margin=new Thickness(0,22,0,0);
        _playLabel=Heading("PLAY      ▶",20);_playLabel.HorizontalAlignment=HorizontalAlignment.Center;
        _playButton=new Border{Width=186,Height=54,CornerRadius=new CornerRadius(14),Child=_playLabel};
        _playButton.MouseLeftButtonUp+=delegate{if(_hiddenLoading!=null)ReopenArtwork();else if(_running==null)Launch(false);};
        actions.Children.Add(_playButton);
        var graphics=SolidButton("Graphics    ›",delegate{_settingsTab="graphics";Show("settings");});
        graphics.Margin=new Thickness(12,0,18,0);graphics.Height=54;graphics.Background=Pal.B("#90181026");graphics.BorderBrush=Pal.Muted;graphics.BorderThickness=new Thickness(1);
        actions.Children.Add(graphics);
        var cache=TextButton("Build shader cache",delegate{Launch(true);});cache.VerticalAlignment=VerticalAlignment.Center;actions.Children.Add(cache);
        var credits=BuildText("Built on CNF’s larp and VIctory    ·    ciips · Atlas 2.2    ·    SASKOMANDO · SAS Launcher FP16",12,Pal.B("#E5DBE8"));
        credits.Margin=new Thickness(0,12,0,0);body.Children.Add(credits);
        _logTail=BuildText(_logTailText,12,Pal.Muted);_logTail.MaxWidth=680;_logTail.Height=20;body.Children.Add(_logTail);
        ShowStatus(_statusText=="Ready"?"●    READY TO PLAY":_statusText,_statusBrush);
        if(!_launchFailed&&!GameFolderOk())ShowStatus("Check the game folder and runtime in Setup",Pal.Amber);
        RefreshPlayButton();return body;
    }
    readonly MediaPlayer _music=new MediaPlayer();
    string[] _playlist=new string[0];int _track;
    bool _playing;
    TextBlock _song,_pause;
    void PlayTrack(int step){
        if((_running!=null&&_loading==null)||_otherProcess!=null)return;if(_online){_index=(_index+step+Tracks.Length)%Tracks.Length;StartRadio();return;}
        if(_playlist.Length==0)return;
        _track=(_track+step+_playlist.Length)%_playlist.Length;
        _song.Text=System.IO.Path.GetFileNameWithoutExtension(_playlist[_track]);_song.ToolTip=_song.Text;
        _music.Open(new Uri(_playlist[_track]));_music.Volume=_level/100.0;_music.IsMuted=_muted;_music.Play();_playing=true;_pause.Text="Ⅱ";
    }
    void SelectMusic(){
        if((_running!=null&&_loading==null)||_otherProcess!=null)return;
        var picker=new Microsoft.Win32.OpenFileDialog{Multiselect=true,Filter="Music|*.mp3;*.wav;*.wma;*.m4a",Title="Choose songs for your play queue"};
        if(picker.ShowDialog(this)!=true||(_running!=null&&_loading==null)||_otherProcess!=null)return;
        StopRadio();_online=false;_playlist=picker.FileNames;_track=0;
        File.WriteAllLines(System.IO.Path.Combine(_appDir,"music-queue.txt"),_playlist);
        PlayTrack(0);
    }
    StackPanel _musicControls;
    UIElement MusicBar(){
        var bar=new DockPanel{Height=56,VerticalAlignment=VerticalAlignment.Bottom,Margin=new Thickness(40,0,40,13),Background=Pal.B("#D00B071A"),LastChildFill=false};
        RoundClip(bar,17);
        var row=new StackPanel{Orientation=Orientation.Horizontal,Margin=new Thickness(22,0,0,0),VerticalAlignment=VerticalAlignment.Center};
        _musicControls=row;bar.Children.Add(row);
        _song=TextButton("♫   "+Tracks[0],delegate{StartRadio();});_song.Width=208;_song.TextTrimming=TextTrimming.CharacterEllipsis;_song.Foreground=Pal.Text;row.Children.Add(_song);
        row.Children.Add(TextButton("◀◀",delegate{PlayTrack(-1);}));
        _pause=TextButton("▶",delegate{if((_running!=null&&_loading==null)||_otherProcess!=null)return;if(_online){if(_web==null)StartRadio();else{_want=!_want;SyncRadio();}return;}if(_playing){_music.Pause();_pause.Text="▶";_playing=false;}else if(_music.Source==null)PlayTrack(0);else{_music.Play();_pause.Text="Ⅱ";_playing=true;}});
        _pause.Margin=new Thickness(16,0,16,0);row.Children.Add(_pause);
        row.Children.Add(TextButton("▶▶",delegate{PlayTrack(1);}));
        var mute=TextButton("Mute",delegate{});mute.Margin=new Thickness(24,0,5,0);mute.Width=53;row.Children.Add(mute);
        double level=40;string prefs=System.IO.Path.Combine(_appDir,"radio-volume.txt");
        if(File.Exists(prefs)){int v;if(int.TryParse(File.ReadAllText(prefs),out v)){level=Math.Abs((double)v)-1;_muted=v<0;}}
        var volume=new Slider{Minimum=0,Maximum=100,Value=level,Width=110,VerticalAlignment=VerticalAlignment.Center,IsMoveToPointEnabled=true};
        row.Children.Add(volume);var percent=BuildText("",13,Pal.Text);percent.Width=50;row.Children.Add(percent);
        Action sync=delegate{_level=(int)Math.Round(volume.Value);_music.Volume=volume.Value/100;_music.IsMuted=_muted;SyncRadio();percent.Text="  "+Math.Round(volume.Value)+"%";mute.Text=_muted?"Unmute":"Mute";};
        sync();mute.MouseLeftButtonUp+=delegate{_muted=!_muted;sync();};volume.ValueChanged+=delegate{sync();};
        row.Children.Add(TextButton("+  Music",delegate{SelectMusic();}));
        foreach(FrameworkElement el in row.Children)el.VerticalAlignment=VerticalAlignment.Center;
        var queue=System.IO.Path.Combine(_appDir,"music-queue.txt");
        if(File.Exists(queue))_playlist=File.ReadAllLines(queue).Where(x=>x.Length>3&&x[1]==':'&&File.Exists(x)).ToArray();
        _music.MediaEnded+=delegate{if(_track+1<_playlist.Length)PlayTrack(1);else{_music.Close();_playing=false;_pause.Text="▶";_track=0;}};
        _music.MediaFailed+=delegate{_playing=false;_pause.Text="▶";_song.Text="Cannot play this file";};
        Closed+=delegate{_music.Close();File.WriteAllText(prefs,((int)(Math.Round(volume.Value)+1)*(_muted?-1:1)).ToString());};
        _song.ToolTip="Play YouTube playlist";
        _updateLink=TextButton("Check for updates",delegate{OnUpdateLinkClicked();});_updateLink.VerticalAlignment=VerticalAlignment.Center;_updateLink.Margin=new Thickness(0,0,22,0);
        DockPanel.SetDock(_updateLink,Dock.Right);bar.Children.Add(_updateLink);
        _gpuMemoryLink=TextButton(GpuMemoryLabel,delegate{ToggleGpuMemory();});
        _gpuMemoryLink.ToolTip="Use GPU memory optimizations on supported hardware. Changes apply on the next launch.";
        _gpuMemoryLink.Foreground=GpuMemoryEnabled ? Pal.Text : Pal.Red;
        _gpuMemoryLink.VerticalAlignment=VerticalAlignment.Center;
        _gpuMemoryLink.Margin=new Thickness(0,0,20,0);
        DockPanel.SetDock(_gpuMemoryLink,Dock.Right);bar.Children.Add(_gpuMemoryLink);
        return bar;
    }
 }
}
namespace GameLauncher {
 public partial class LauncherWindow {
    readonly Image _photo=PhotoLayer(),_next=PhotoLayer();
    static Image PhotoLayer(){return new Image{Stretch=Stretch.UniformToFill,RenderTransformOrigin=new Point(.5,.5),RenderTransform=new ScaleTransform()};}
    static BitmapImage Scene(string name){
        using(var file=typeof(LauncherWindow).Assembly.GetManifestResourceStream("scene."+name)){
            var img=new BitmapImage();img.BeginInit();img.CacheOption=BitmapCacheOption.OnLoad;
            if(name.Length==5)img.DecodePixelWidth=1600;
            img.StreamSource=file;img.EndInit();img.Freeze();return img;
        }
    }
    readonly Random _random=new Random();
    int[] _order;
    int _current=-1,_future=-1,_lastIntro=-1;
    double _elapsed;
    Border _splash;
    Image _mark;
    readonly System.Windows.Threading.DispatcherTimer _sceneTimer=new System.Windows.Threading.DispatcherTimer{Interval=TimeSpan.FromMilliseconds(33)};
    readonly System.Diagnostics.Stopwatch _sceneClock=new System.Diagnostics.Stopwatch();
    bool _resumeMusic;
    void UpdatePlayback(){
        bool game=_running!=null||_otherProcess!=null;
        if(_online){
            if(!RadioAllowed&&_web!=null){_resumeMusic=_want;StopRadio();}
            else if(RadioAllowed&&_resumeMusic){_resumeMusic=false;StartRadio();}
        }else if(game&&_loading==null&&_playing){
            _music.Pause();_resumeMusic=true;_playing=false;_pause.Text="▶";
        }else if((!game||_loading!=null)&&_resumeMusic){
            _resumeMusic=false;_music.Play();_playing=true;_pause.Text="Ⅱ";
        }
        if(game||WindowState==WindowState.Minimized||!IsLoaded){
            _sceneTimer.Stop();_sceneClock.Reset();
        }else if(!_sceneTimer.IsEnabled){
            _sceneClock.Restart();_sceneTimer.Start();
        }
    }
    void AttachScenes(Grid root){
        _order=new[]{0}.Concat(Enumerable.Range(1,7).OrderBy(i=>_random.Next())).ToArray();
        _mark=new Image{Width=446,Height=446};
        _splash=new Border{Child=_mark,Background=Brushes.Black,Cursor=Cursors.Hand};
        root.Children.Add(_splash);
        _splash.MouseLeftButtonUp+=delegate{_elapsed=5.1;DrawScene(_elapsed);};
        PreviewKeyDown+=delegate(object sender,KeyEventArgs e){if(_splash.Visibility==Visibility.Visible && e.Key==Key.Escape){_elapsed=5.1;DrawScene(_elapsed);e.Handled=true;}};
        DrawScene(0);
        _sceneTimer.Tick+=delegate{
            double delta=_sceneClock.Elapsed.TotalSeconds;_sceneClock.Restart();
            _elapsed+=Math.Min(delta,.1);DrawScene(_elapsed);
        };
        Activated+=delegate{
            if(_page=="builds"&&!_importing&&_otherProcess==null&&_other!=null&&!Directory.Exists(_other.Root))RefreshLibrary();
        };
        Loaded+=delegate{UpdatePlayback();};
        StateChanged+=delegate{UpdatePlayback();};
        Closed+=delegate{_sceneTimer.Stop();};
    }
    void DrawScene(double time){
        if(time<5.1){
            int frame=(int)(time*30);
            if(frame!=_lastIntro){
                _lastIntro=frame;
                _mark.Source=Scene("intro"+frame+".jpg");
                byte[] pixel=new byte[4];
                ((BitmapSource)_mark.Source).CopyPixels(new Int32Rect(0,0,1,1),pixel,4,0);
                _splash.Background=new SolidColorBrush(Color.FromRgb(pixel[2],pixel[1],pixel[0]));
            }
            if(time<4.5)return;
            _splash.Opacity=(5.1-time)/.6;
        }else if(_splash.Visibility==Visibility.Visible){_splash.Visibility=Visibility.Collapsed;_mark.Source=null;}
        var t=Math.Max(0,time-5.1);
        int index=(int)(t/12)%8;
        double phase=t%12;
        if(_current!=_order[index]){
            _current=_order[index];
            _photo.Source=_future==_current?_next.Source:Scene(_current+".jpg");
            _next.Source=null;_future=-1;
            if(index==0&&t>=96)_order=new[]{0}.Concat(Enumerable.Range(1,7).OrderBy(i=>_random.Next())).ToArray();
        }
        if(phase>=9&&_future<0){_future=_order[(index+1)%8];_next.Source=Scene(_future+".jpg");}
        double mix=Math.Max(0,(phase-10)/2);
        _next.Opacity=mix*mix*(3-2*mix);
        var first=(ScaleTransform)_photo.RenderTransform;first.ScaleX=first.ScaleY=1+.003*(phase+2);
        var second=(ScaleTransform)_next.RenderTransform;second.ScaleX=second.ScaleY=1+.006*mix;
    }
 }
}
