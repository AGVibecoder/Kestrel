using System;
using System.IO;
using System.Windows;
using System.Windows.Controls;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.Wpf;

namespace GameLauncher {
 public partial class LauncherWindow {
    static readonly string[] Tracks={"RHYNO", "Love Is a Long Road", "Flower in a Hurricane", "Starting from Zero", "Hot Together", "My Only Vice", "Go Easy", "The Night’s Coming", "Speedboat Sunset", "That’s It", "Let’s Rock", "Bigger", "Macacoa 2000", "Getaway Driver"};
    static readonly string[] Artists={"Travis Scott", "Tom Petty", "Justice feat. Tame Impala, SZA & King Gizzard & The Lizard Wizard", "Justice feat. Michael McDonald", "The Pointer Sisters", "Justice feat. The Weeknd", "Dua Lipa", "Justice feat. Djo", "Justice", "Yung Lean feat. Future & Metro Boomin", "Kodak Black & Don Toliver", "Burna Boy", "Rauw Alejandro", "Justice"};
    readonly System.Collections.Generic.List<TextBlock> _songs=new System.Collections.Generic.List<TextBlock>();
    const string PlayerUrl="https://com.agvibecoder.kestrel/index.html";
    WebView2 _web;
    DockPanel _radio;
    bool _online=true, _ready, _want=true;
    int _index, _level=40;
    bool _muted;
    bool RadioAllowed {get{return IsLoaded && WindowState!=WindowState.Minimized && (_running==null || _loading!=null) && _otherProcess==null;}}

    bool _showSide, _sizing;
    internal static Size MinimumShell(Size area,bool show){
        // Keep the 1180 x 720 design at 80% or larger where possible.
        return new Size(Math.Min(area.Width,944+(show?384:0)),Math.Min(area.Height,576));
    }
    Rect CurrentArea(){
        var source=PresentationSource.FromVisual(this);
        if(source==null || source.CompositionTarget==null)return SystemParameters.WorkArea;
        var screen=System.Windows.Forms.Screen.FromHandle(new System.Windows.Interop.WindowInteropHelper(this).Handle).WorkingArea;
        return Rect.Transform(new Rect(screen.X,screen.Y,screen.Width,screen.Height),source.CompositionTarget.TransformFromDevice);
    }
    void UpdateLimits(){
        if(_loading!=null || _sizing || WindowState==WindowState.Minimized)return;
        _sizing=true;
        try {
            var area=CurrentArea();
            var min=MinimumShell(area.Size,_showSide);
            MinWidth=min.Width;MinHeight=min.Height;
            if(WindowState==WindowState.Normal){
                if(Width>area.Width)Width=area.Width;
                if(Height>area.Height)Height=area.Height;
            }
        }finally{_sizing=false;}
    }
    void FitShell(bool show){
        if(_loading!=null || WindowState==WindowState.Minimized || show==_showSide)return;
        var area=CurrentArea();
        var width=Width+(show?384:-384);
        _showSide=show;
        ArrangeShell();
        UpdateLimits();
        if(WindowState!=WindowState.Normal)return;
        Width=Math.Max(MinWidth,Math.Min(width,area.Width));
        if(IsLoaded && !Double.IsNaN(Left))Left=Math.Max(area.Left,Math.Min(Left,area.Right-Width));
    }
    void AttachRadio(DockPanel dock){
        FitShell(true);
        var side=new DockPanel{Width=384,Background=Pal.B("#161121")};
        DockPanel.SetDock(side,Dock.Right);
        dock.Children.Add(side);
        var header=new DockPanel{Height=40,Margin=new Thickness(16,44,16,6)};
        var close=TextButton("Pause & hide",delegate{StopRadio();});
        DockPanel.SetDock(close,Dock.Right);header.Children.Add(close);
        header.Children.Add(Heading("YouTube",19));
        DockPanel.SetDock(header,Dock.Top);side.Children.Add(header);
        _radio=new DockPanel{Width=360,Height=203,Background=Pal.Panel};
        DockPanel.SetDock(_radio,Dock.Top);side.Children.Add(_radio);
        var label=BuildText("PLAY QUEUE",12,Pal.Muted);
        label.Margin=new Thickness(18,22,0,10);DockPanel.SetDock(label,Dock.Top);side.Children.Add(label);
        var list=new StackPanel();
        side.Children.Add(new ScrollViewer{Content=list,VerticalScrollBarVisibility=ScrollBarVisibility.Auto,FocusVisualStyle=null,Margin=new Thickness(0,0,6,14)});
        for(int i=0;i<Tracks.Length;i++){
            int track=i;
            var button=TextButton((i+1).ToString("00")+"     "+Tracks[i],delegate{_index=track;StartRadio();});
            button.Margin=new Thickness(18,8,10,1);
            button.ToolTip=Artists[i];
            list.Children.Add(button);_songs.Add(button);
            var artist=BuildText(Artists[i],11,Pal.Muted);
            artist.TextTrimming=TextTrimming.CharacterEllipsis;
            artist.Margin=new Thickness(48,0,10,6);list.Children.Add(artist);
        }
        Loaded+=delegate{StartRadio();};
        Closed+=delegate{StopRadio();};
    }
    void StopRadio(){
        _want=false;_ready=false;
        if(_web!=null){
            var old=_web;_web=null;
            _radio.Children.Remove(old);old.Dispose();
        }
        if(!_resumeMusic){
            ((DockPanel)_radio.Parent).Visibility=Visibility.Collapsed;
            FitShell(false);
        }
        if(_online){_playing=false;_pause.Text="▶";_song.Text="♫   "+Tracks[_index];}
    }
    void RadioError(string message){
        StopRadio();_song.Text=message;_song.ToolTip=message+" · Click to retry or use + Music";
    }
    async void StartRadio(){
        if(!RadioAllowed)return;
        _resumeMusic=false;_music.Close();_online=true;_want=true;
        _song.Text="♫   "+Tracks[_index];_song.ToolTip=Artists[_index];
        for(int i=0;i<_songs.Count;i++)_songs[i].Foreground=i==_index?Pal.RedHover:Pal.Text;
        Dispatcher.BeginInvoke(new Action(delegate{_songs[_index].BringIntoView();}));
        if(_web!=null){SyncRadio();return;}
        WebView2 view=null;
        try{
            var folder=System.IO.Path.Combine(_appDir,"Player");
            if(!File.Exists(System.IO.Path.Combine(folder,"index.html")))throw new FileNotFoundException();
            view=new WebView2();_web=view;
            _radio.Children.Add(view);((DockPanel)_radio.Parent).Visibility=Visibility.Visible;FitShell(true);
            view.CreationProperties=new CoreWebView2CreationProperties{
                UserDataFolder=System.IO.Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"Kestrel","Radio")};
            await view.EnsureCoreWebView2Async();
            if(view!=_web)return;
            var core=view.CoreWebView2;
            core.SetVirtualHostNameToFolderMapping("com.agvibecoder.kestrel",folder,CoreWebView2HostResourceAccessKind.Deny);
            core.NavigationStarting+=(s,e)=>{if(e.Uri!=PlayerUrl)e.Cancel=true;};
            core.NewWindowRequested+=(s,e)=>{
                e.Handled=true;
                Uri url;
                if(Uri.TryCreate(e.Uri,UriKind.Absolute,out url)&&url.Scheme=="https"&&
                   (url.Host=="youtube.com"||url.Host.EndsWith(".youtube.com",StringComparison.OrdinalIgnoreCase))){
                    try{System.Diagnostics.Process.Start(url.AbsoluteUri);}catch(System.ComponentModel.Win32Exception){}
                }
            };
            core.WebMessageReceived+=(s,e)=>{
                if(view!=_web||e.Source!=PlayerUrl)return;
                string msg=e.TryGetWebMessageAsString();
                Dispatcher.BeginInvoke(new Action(delegate{
                    if(view!=_web)return;
                    switch(msg){
                        case "ready": _ready=true;SyncRadio();break;
                        case "playing": _playing=_want=true;_pause.Text="Ⅱ";_song.Text="♫   "+Tracks[_index];break;
                        case "paused": _playing=_want=false;_pause.Text="▶";break;
                        case "blocked": _playing=_want=false;_pause.Text="▶";_song.Text="Press play in YouTube";break;
                        case "ended": if(_index+1<Tracks.Length){_index++;StartRadio();}else{_index=0;StopRadio();}break;
                        default:
                            if(msg.StartsWith("error",StringComparison.Ordinal) && _index+1<Tracks.Length){_index++;StartRadio();}
                            else RadioError("YouTube unavailable · Retry");
                            break;
                    }
                }));
            };
            core.Navigate(PlayerUrl);
        }catch(Exception){if(_web==view)RadioError("Check WebView2 · Retry");}
    }
    async void SyncRadio(){
        var view=_web;
        if(!_online||!_ready||view==null)return;
        try{
            await view.ExecuteScriptAsync(String.Format(System.Globalization.CultureInfo.InvariantCulture,
                "update({0},{1},{2},{3})",_index,_level,_muted?"true":"false",
                _want&&RadioAllowed?"true":"false"));
        }catch(Exception){if(view==_web)RadioError("YouTube unavailable · Retry");}
    }
 }
}
