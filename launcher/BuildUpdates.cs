using System;
using System.IO;
using System.Linq;
using System.Collections.Generic;
using System.Text.RegularExpressions;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;

namespace GameLauncher {
 internal static partial class RuntimeLibrary {
    static bool Within(string a,string b){
        return (a+"\\").StartsWith(b+"\\",StringComparison.OrdinalIgnoreCase);
    }
    static string ExternalPath(string app,string path){
        if(!Regex.IsMatch(path,@"^[A-Za-z]:\\")||path.IndexOf(':',2)>=0)throw new IOException("Choose a local build folder.");
        string root=Path.GetFullPath(path).TrimEnd('\\');
        if(root.Length<4||Within(root,app)||Within(app,root)||File.Exists(Path.Combine(root,Brand.TitleExe)))
            throw new IOException("Select a separate vendor installation, outside Kestrel and the game.");
        for(var d=new DirectoryInfo(root);d!=null;d=d.Parent)NoLink(d.FullName);
        return root;
    }
    public static void Track(string root,BuildSource src,string tag,string asset){
        if(string.IsNullOrWhiteSpace(tag)||tag.Any(char.IsControl)||asset.Any(char.IsControl))throw new IOException("Invalid release details.");
        File.WriteAllLines(Path.Combine(root,".source"),new[]{src.Url,tag,asset});
    }
    public static RuntimeBuild Link(string app,string path,BuildSource vendor,string tag){
        string root=ExternalPath(app,path);
        if(All(app).Any(b=>Within(root,b.Root)||Within(b.Root,root)))throw new IOException("Already linked or nested in another build.");
        string bin=Path.Combine(root,"bin");
        NoLink(bin);
        string file=Path.Combine(bin,"larp.exe");
        NoLink(file);CheckImage(file);
        if(File.Exists(Path.Combine(bin,"kestrel.exe")))throw new IOException("Choose one third-party runtime.");
        string marker=Path.Combine(root,".managed-version");
        string id=File.Exists(marker)?File.ReadAllText(marker):Guid.NewGuid().ToString("N");
        if(!Regex.IsMatch(id,@"\A[a-f0-9]{32}\z"))throw new IOException("Invalid installation record.");
        string slot=Path.Combine(EnsureLibrary(app),id);
        if(Directory.Exists(slot))throw new IOException("This installation already has a link.");
        Directory.CreateDirectory(slot);
        File.WriteAllLines(Path.Combine(slot,".target"),new[]{vendor.Name+" "+tag,"larp.exe",HashFile(file)});
        Track(slot,vendor,tag,"");
        File.WriteAllText(Path.Combine(slot,".link"),root);
        return Open(app,id);
    }
    public static void Unlink(string app,RuntimeBuild b){
        if(!b.Linked||Open(app,b.Id).Root!=b.Root)throw new IOException("Check this build first.");
        var slot=Path.Combine(Library(app),b.Id);
        Directory.Move(slot,slot+".unlinked-"+Guid.NewGuid().ToString("N"));
        if(LoadId(app)==b.Id)File.WriteAllText(Path.Combine(app,"active-build.txt"),"");
    }
    public static string Previous(RuntimeBuild b){return b.Root+".previous-"+b.Id;}
    static void CopyTree(string from,string to){
        NoLink(from);
        Directory.CreateDirectory(to);NoLink(to);
        foreach(var p in Directory.EnumerateFileSystemEntries(from)){
            NoLink(p);
            var dest=Path.Combine(to,Path.GetFileName(p));
            if(Directory.Exists(p))CopyTree(p,dest);
            else File.Copy(p,dest,false);
        }
    }
    static void Migrate(RuntimeBuild old,RuntimeBuild next){
        foreach(var name in new[]{"data","controls.ini","game-dir.txt","user.env","launcher-settings.ini"}){
            string from=Path.Combine(old.Root,name),to=Path.Combine(next.Root,name);
            if(Directory.Exists(from)&&name=="data")CopyTree(from,to);
            else if(File.Exists(from)){NoLink(from);File.Copy(from,to,true);}
        }
        // Keep the new option schema. Copy only compatible key/value pairs.
        var opts=BuildOption.Detect(next);
        var overrides=new List<string>();
        foreach(var name in new[]{"options.ini","build-options.ini"}){
            var oldPath=Path.Combine(old.Root,name);
            if(!File.Exists(oldPath))continue;
            NoLink(oldPath);
            var dst=Path.Combine(next.Root,name);
            var text=File.Exists(dst)?File.ReadAllText(dst):"";
            foreach(Match m in Regex.Matches(File.ReadAllText(oldPath),@"(?im)^[ \t]*(\w+)[ \t]*=[ \t]*([\w.,-]+)[ \t]*(?:[;#].*)?\r?$")){
                var key=m.Groups[1].Value.ToLowerInvariant();var v=m.Groups[2].Value;
                var opt=opts.FirstOrDefault(x=>x.Key==key);
                if(!(opt!=null&&opt.Choices!=null&&opt.Choices.Contains(v))&&
                   !(key=="stream_budget"&&Regex.IsMatch(v,@"^(default|[1-9]\d{0,6})$"))&&
                   !(key=="frame_rate"&&Regex.IsMatch(v,"^(30|40|60)$"))&&
                   !(key=="fsr_fg_version"&&Regex.IsMatch(v,@"^(default|\d+(\.\d+){0,2})$")))continue;
                if(name=="build-options.ini"){if(opt!=null)overrides.Add(key+" = "+v);}
                else text=Regex.Replace(text,@"(?im)^([ \t]*"+key+@"[ \t]*=[ \t]*)[\w.,-]+",mm=>mm.Groups[1].Value+v);
            }
            if(name=="options.ini"&&File.Exists(dst))File.WriteAllText(dst,text);
        }
        if(overrides.Count>0)File.WriteAllLines(Path.Combine(next.Root,"build-options.ini"),overrides);
        var info=Path.Combine(next.Root,"BUILD.txt");
        if(File.Exists(info)&&Regex.IsMatch(File.ReadAllText(info),@"(?im)^Shader Cache Impact:\s*vs\s+"+Regex.Escape(old.Tag)+@":\s*NONE\b")
             &&Directory.Exists(Path.Combine(old.Root,"cache")))
            CopyTree(Path.Combine(old.Root,"cache"),Path.Combine(next.Root,"cache"));
    }
    static void CheckCurrent(string app,RuntimeBuild b){
        var actual=Open(app,b.Id);
        if(b.BuiltIn||actual.Root!=b.Root||actual.Hash!=b.Hash||actual.Vendor!=b.Vendor||actual.Tag!=b.Tag)
            throw new IOException("Installation changed. Reopen Builds.");
        Verify(actual);
        using(File.Open(b.Exe,FileMode.Open,FileAccess.Read,FileShare.None)){}
    }
    public static RuntimeBuild Activate(string app,RuntimeBuild b,RuntimeBuild incoming){
        CheckCurrent(app,b);
        string backup=Previous(b),slot=Path.Combine(Library(app),b.Id);
        string stage=b.Root+".stage-"+Guid.NewGuid().ToString("N");
        bool rollback=incoming==null;
        if(rollback){
            incoming=ReadInstall(app,b.Id,slot,backup);
            stage=backup;
        }
        if(incoming.Vendor!=b.Vendor||incoming.FileName!=b.FileName||incoming.Root==b.Root)
            throw new IOException("This package does not match the installed runtime.");
        Verify(incoming);
        if(!rollback){
            if(Directory.Exists(stage))throw new IOException("Staging folder already exists.");
            CopyTree(incoming.Root,stage);
            if(b.Linked)File.WriteAllText(Path.Combine(stage,".managed-version"),b.Id);
            var staged=ReadInstall(app,b.Id,slot,stage);
            Verify(staged);
            Migrate(b,staged);
        }
        CheckCurrent(app,b);
        var keep=backup+".archive-"+Guid.NewGuid().ToString("N");
        if(rollback)keep=b.Root+".swap-"+Guid.NewGuid().ToString("N");
        bool rotated=false,moved=false,placed=false;
        try{
            if(!rollback&&Directory.Exists(backup)){NoLink(backup);Directory.Move(backup,keep);rotated=true;}
            Directory.Move(b.Root,rollback?keep:backup);moved=true;
            Directory.Move(stage,b.Root);placed=true;
            var current=Open(app,b.Id);Verify(current);
            if(rollback)Directory.Move(keep,backup);
            return current;
        }catch{
            if(placed)Directory.Move(b.Root,stage);
            if(moved)Directory.Move(rollback?keep:backup,b.Root);
            if(rotated)Directory.Move(keep,backup);
            throw;
        }
    }
    public static bool Newer(string old,string tag){
        var pattern=@"(?i)^(?:[a-z_-]*?)v?(\d+\.\d+(?:\.\d+){0,2})(?:[-_]amd)?$";
        var a=Regex.Match(old,pattern);var b=Regex.Match(tag,pattern);
        Version x,y;
        return a.Success&&b.Success&&Version.TryParse(a.Groups[1].Value,out x)&&Version.TryParse(b.Groups[1].Value,out y)&&y>x;
    }
    public static ReleaseAsset MatchAsset(RuntimeBuild b,BuildSource s,ReleaseInfo r){
        if(s.Url!=b.Vendor||r.prerelease||r.draft||!Newer(b.Tag,r.tag_name))return null;
        var files=s.Packages(r).Where(a=>!Regex.IsMatch(a.name,@"(?i)nvidia|cuda|arm64|intel|macos|patch|delta")).ToList();
        Func<string,string> family=name=>Regex.Replace(name.ToLowerInvariant(),@"v?\d+\.\d+(?:\.\d+){0,2}","@");
        if(!string.IsNullOrEmpty(b.Asset))files=files.Where(a=>family(a.name)==family(b.Asset)).ToList();
        else if(files.Any(a=>a.name.ToLowerInvariant().Contains("amd")))files=files.Where(a=>a.name.ToLowerInvariant().Contains("amd")).ToList();
        return files.Count==1?files[0]:null;
    }
 }

 public partial class LauncherWindow {
    readonly Dictionary<string,ReleaseInfo> _checkedReleases=new Dictionary<string,ReleaseInfo>();
    string UpdateBadge(RuntimeBuild b){
        ReleaseInfo r;
        if(b.Vendor==null||!_checkedReleases.TryGetValue(b.Vendor,out r))return "";
        return RuntimeLibrary.Newer(b.Tag,r.tag_name)?"   ↑ "+r.tag_name:"";
    }
    bool LibraryBusy(){return _importing||_running!=null||_otherProcess!=null;}
    void UpdateControls(StackPanel head,RuntimeBuild b){
        var line=BuildRow(head);
        if(b.Vendor==null){line.Children.Add(TextButton("Connect update source",delegate{LinkFolder(b);}));return;}
        var current=BuildText((b.Linked?"Linked   ":"Installed   ")+b.Tag+UpdateBadge(b),13,Pal.Green);
        current.ToolTip=b.Vendor+"\n"+b.Root;current.MaxWidth=215;current.TextWrapping=TextWrapping.NoWrap;
        current.VerticalAlignment=VerticalAlignment.Center;line.Children.Add(current);
        var check=TextButton("Check & update",delegate{UpdateBuilds(new[]{b},false);});
        check.Margin=new Thickness(16,0,14,0);line.Children.Add(check);
        if(Directory.Exists(RuntimeLibrary.Previous(b)))
            line.Children.Add(TextButton("Roll back",delegate{RestoreBuild(b);}));
    }
    void UnlinkFolder(RuntimeBuild b){
        if(LibraryBusy())return;
        if(MessageBox.Show(this,"Unlink this folder? All files stay in place.\n\n"+b.Root,Brand.Name,MessageBoxButton.YesNo)!=MessageBoxResult.Yes)return;
        try{RuntimeLibrary.Unlink(_appDir,b);_notice="Folder unlinked.";}
        catch(Exception e){Message(e.Message);}
        RefreshLibrary();
    }
    void LinkFolder(RuntimeBuild existing){
        if(LibraryBusy())return;
        try{
            string folder;
            if(existing==null){
                using(var dialog=new System.Windows.Forms.FolderBrowserDialog{Description="Choose the vendor folder containing bin\\larp.exe",ShowNewFolderButton=false}){
                    if(dialog.ShowDialog()!=System.Windows.Forms.DialogResult.OK)return;
                    folder=dialog.SelectedPath;
                }
            }else folder=existing.Root;
            var info=System.IO.Path.Combine(folder,"BUILD.txt");
            string details=existing==null?"":existing.Name;
            if(File.Exists(info)&&new FileInfo(info).Length<65536)details=File.ReadAllText(info);
            var vendors=_sources.Where(x=>!x.Community&&x.Repo!=Brand.Repo).ToArray();
            var suggested=vendors.Where(x=>details.IndexOf(x.Url.TrimEnd('/')+"/",StringComparison.OrdinalIgnoreCase)>=0).ToArray();
            var found=Regex.Match(details,@"(?i)\bv?\d+\.\d+(?:\.\d+){0,2}(?:-amd)?\b");
            var form=new Window{Owner=this,Title="Link update source",Width=510,SizeToContent=SizeToContent.Height,WindowStartupLocation=WindowStartupLocation.CenterOwner,Background=Pal.Bg,Foreground=Pal.Text,ResizeMode=ResizeMode.NoResize};
            var box=new StackPanel{Margin=new Thickness(22)};form.Content=box;
            box.Children.Add(BuildText(folder,14,Pal.Text));
            box.Children.Add(BuildText("Confirm the publisher and installed release tag. Updates replace this folder and keep the previous version beside it.",13,Pal.Muted));
            var combo=new ComboBox{ItemsSource=vendors.Select(x=>x.Name+"   /   "+x.Repo).ToArray(),Margin=new Thickness(0,12,0,8),Height=30};
            combo.SelectedIndex=Array.IndexOf(vendors,suggested.Length==1?suggested[0]:_source);
            box.Children.Add(combo);
            box.Children.Add(BuildText("Installed version",13,Pal.Text));
            var version=new TextBox{Text=found.Value,Height=30,Margin=new Thickness(0,4,0,15)};
            box.Children.Add(version);
            box.Children.Add(LibraryButton("Link build",()=>{
                if(combo.SelectedIndex<0||!Regex.IsMatch(version.Text.Trim(),@"^[a-zA-Z0-9._+-]{1,70}$")){
                    MessageBox.Show(form,"Select a publisher and enter the installed version.");return;
                }
                form.DialogResult=true;
            },true));
            if(form.ShowDialog()!=true)return;
            var src=vendors[combo.SelectedIndex];var tag=version.Text.Trim();
            if(existing==null)PickOther(RuntimeLibrary.Link(_appDir,folder,src,tag));
            else{
                RuntimeLibrary.Verify(existing);
                RuntimeLibrary.Track(folder,src,tag,"");
                PickOther(RuntimeLibrary.Open(_appDir,existing.Id));
            }
            _picker=false;_history=null;_notice="Linked to "+src.Url;RefreshLibrary();
        }catch(Exception e){Message(e.Message);}
    }
    async void RestoreBuild(RuntimeBuild b){
        if(LibraryBusy())return;
        if(MessageBox.Show(this,"Restore the previous build and its save snapshot?\n\nYour current build, including newer saves, will be kept in\n"+RuntimeLibrary.Previous(b),Brand.Name,MessageBoxButton.YesNo,MessageBoxImage.Question,MessageBoxResult.No)!=MessageBoxResult.Yes)return;
        _importing=true;_notice="Restoring…";RefreshLibrary();
        try{var restored=await Task.Run(()=>RuntimeLibrary.Activate(_appDir,b,null));PickOther(restored);_notice="Restored "+restored.DisplayName;}
        catch(Exception e){Message(e.Message);}
        finally{_importing=false;RefreshLibrary();}
    }
    class PlanItem { public RuntimeBuild Build;public BuildSource Source;public ReleaseAsset Asset; }
    async void UpdateBuilds(IEnumerable<RuntimeBuild> builds,bool all){
        if(LibraryBusy())return;
        _picker=false;_history=null;_importing=true;_notice="Checking installed versions…";RefreshLibrary();
        var report=new List<string>();var queue=new List<PlanItem>();
        try{
            var results=new Dictionary<string,ReleaseInfo>();
            foreach(var b in builds){
                try{
                    var vendor=_sources.FirstOrDefault(x=>!x.Community&&x.Url==b.Vendor);
                    if(vendor==null){report.Add(b.DisplayName+" — connect an update source first.");continue;}
                    ReleaseInfo latest;
                    if(!results.TryGetValue(vendor.Url,out latest)){
                        latest=await Task.Run(()=>vendor.Latest());
                        _checkedReleases[vendor.Url]=results[vendor.Url]=latest;
                        vendor.Current=latest.tag_name;
                    }
                    var zip=RuntimeLibrary.MatchAsset(b,vendor,latest);
                    if(zip==null){
                        report.Add(b.DisplayName+" — "+(latest.tag_name.TrimStart('v')==b.Tag.TrimStart('v')?"Up to date":"No matching newer full ZIP. Latest tag "+latest.tag_name));
                        continue;
                    }
                    var src=new BuildSource{Name=vendor.Name,Url=vendor.Url,Version=latest.tag_name};
                    queue.Add(new PlanItem{Source=src,Asset=zip,Build=b});
                }catch(Exception e){report.Add(b.DisplayName+" — "+e.Message);}
            }
            if(queue.Count>0){
                string summary=string.Join("\n\n",queue.Select(q=>q.Source.Name+"   "+q.Build.Tag+" → "+q.Source.Version+"\n"+q.Source.Url+"\n"+q.Asset.name+(string.IsNullOrEmpty(q.Asset.digest)?" (no publisher digest)":"")+"\n"+q.Build.Root));
                if(MessageBox.Show(this,"Close vendor programs first. Keep saves and compatible settings. Previous folders stay beside each installation. Extra files such as mods stay in the backup.\n\n"+summary,all?"Confirm updates":"Confirm update",MessageBoxButton.YesNo,MessageBoxImage.Question,MessageBoxResult.No)!=MessageBoxResult.Yes){_notice="Update cancelled.";return;}
                foreach(var q in queue){
                    _notice="Updating "+q.Build.DisplayName+"…";RefreshLibrary();
                    try{
                        var current=await Task.Run(()=>InstallUpdate(q));
                        if(_other!=null&&_other.Id==current.Id)PickOther(current);
                        report.Add(current.DisplayName+" — updated.");
                    }catch(Exception e){report.Add(q.Build.DisplayName+" — "+e.Message);}
                }
            }
            if(report.Count==0)report.Add("Download or link a build first.");
            _notice=report[0];Message(string.Join("\n",report));
        }catch(Exception e){Message(e.Message);}
        finally{_importing=false;RefreshLibrary();}
    }
    RuntimeBuild InstallUpdate(PlanItem q){
        var scratch=System.IO.Path.Combine(RuntimeLibrary.EnsureLibrary(_appDir),".download-"+Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(scratch);
        try{
            var next=q.Source.Download(scratch,q.Asset);
            return RuntimeLibrary.Activate(_appDir,q.Build,next);
        }finally{
            try{Directory.Delete(scratch,true);}catch(IOException){}catch(UnauthorizedAccessException){}
        }
    }
 }
}
