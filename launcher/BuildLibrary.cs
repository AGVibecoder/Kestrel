using System;
using System.Diagnostics;
using System.Net;
using System.Web.Script.Serialization;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using IOPath = System.IO.Path;

namespace GameLauncher
{
    internal sealed class RuntimeBuild
    {
        public string Id, Root, Name, FileName, Hash, Vendor, Tag, Asset;
        public bool Linked;
        internal string LauncherPath, LauncherHash;
        public string DisplayName {get{
            string shortName=Name.Split(new[]{" · "},StringSplitOptions.None)[0];
            var tag=Regex.Match(shortName,@"(?i)thanos[- ]larp[- ]v?(\d+(?:\.\d+)+.*)$");
            return tag.Success?"Thanos-Larp v"+tag.Groups[1].Value:shortName;
        }}
        public override string ToString(){return Label;}
        public string Exe { get { return Path.Combine(Root, "bin", FileName); } }
        public string Label { get { return Id == "builtin" ? Name : Name + " · " + Hash.Substring(0, 8); } }
        public bool BuiltIn { get { return Id == "builtin"; } }
    }

    internal static partial class RuntimeLibrary
    {
        const long Limit = 4L * 1024 * 1024 * 1024;
        static readonly Regex Reserved = new Regex(@"^(CON|PRN|NUL|AUX|COM[1-9]|LPT[1-9])($|\.)", RegexOptions.IgnoreCase);
        static readonly Regex Engine = new Regex(@"(^|/)bin/(kestrel|larp)\.exe$", RegexOptions.IgnoreCase);
        public static string Library(string app) { return Path.GetFullPath(Path.Combine(app,"Imported Builds")); }
        public static string EnsureLibrary(string app){
            var dir=Library(app);
            var old=Path.Combine(app,"builds");
            if(Directory.Exists(old)){
                NoLink(old);
                foreach(var path in Directory.GetDirectories(old)){
                    string id=Path.GetFileName(path);
                    if(!Regex.IsMatch(id,@"\A[a-f0-9]{32}\z")||!File.Exists(Path.Combine(path,".target")))continue;
                    NoLink(path);
                    Directory.CreateDirectory(dir);NoLink(dir);
                    string to=Path.Combine(dir,id);
                    if(!Directory.Exists(to))Directory.Move(path,to);
                }
            }
            Directory.CreateDirectory(dir);NoLink(dir);return dir;
        }
        public static bool Remove(string app,RuntimeBuild b,Func<string,bool> recycle){
            if(b.BuiltIn||b.Linked)throw new IOException("Cannot remove the bundled runtime.");
            var current=Open(app,b.Id);
            if(!String.Equals(current.Root,b.Root,StringComparison.OrdinalIgnoreCase)||current.Hash!=b.Hash)
                throw new IOException("Build changed. Reopen Builds.");
            if(!recycle(current.Root)||Directory.Exists(current.Root))return false;
            if(LoadId(app)==b.Id)File.WriteAllText(Path.Combine(app,"active-build.txt"),"");
            return true;
        }
        static readonly Regex Publisher=new Regex(@"\A[a-z0-9 _.-]*launcher[a-z0-9 _.-]*\.(exe|cmd|bat)\z",RegexOptions.IgnoreCase);
        static string FindLauncher(string root){
            NoLink(root);
            var files=Directory.GetFiles(root,"*",SearchOption.TopDirectoryOnly);
            var exes=files.Where(x=>String.Equals(Path.GetExtension(x),".exe",StringComparison.OrdinalIgnoreCase)).ToArray();
            if(exes.Length==1)return exes[0];
            var named=files.Where(x=>Publisher.IsMatch(Path.GetFileName(x))).ToArray();
            var native=named.Where(x=>x.EndsWith(".exe",StringComparison.OrdinalIgnoreCase)).ToArray();
            return native.Length==1?native[0]:named.Length==1?named[0]:null;
        }
        public static bool HasLauncher(RuntimeBuild b){
            if(b==null||b.BuiltIn)return false;
            try{
                if(b.LauncherPath!=null)return true;
                var file=FindLauncher(b.Root);
                if(file==null)return false;
                NoLink(file);
                var record=Path.Combine(b.Root,".publisher");
                string hash;
                if(!b.Linked&&File.Exists(record)){
                    NoLink(record);
                    var pair=File.ReadAllLines(record);
                    if(pair.Length!=2||!String.Equals(Path.GetFileName(file),pair[0],StringComparison.OrdinalIgnoreCase))return false;
                    hash=pair[1];
                }else{
                    // Previously imported and linked folders have no trusted launcher record.
                    // Keep the selection in memory without modifying the vendor folder.
                    hash=HashFile(file);
                }
                b.LauncherHash=hash;b.LauncherPath=file;
                return true;
            }catch(IOException){return false;}catch(UnauthorizedAccessException){return false;}catch(InvalidDataException){return false;}
        }
        public static string Original(RuntimeBuild b){
            if(!HasLauncher(b))return null;
            var file=FindLauncher(b.Root);
            if(file==null||file!=b.LauncherPath)throw new IOException("Launcher selection changed. Select the build again.");
            NoLink(file);
            if(HashFile(file)!=b.LauncherHash)throw new IOException("Original launcher changed. Check the build or import a fresh ZIP.");
            return file;
        }
        static void NoLink(string dir) {
            if ((File.GetAttributes(dir) & FileAttributes.ReparsePoint) != 0)
                throw new InvalidDataException("A linked folder cannot be used for a build.");
        }
        static string EntryName(string raw) {
            string name=raw.Replace('\\','/');
            if (name.EndsWith("/")) name=name.Substring(0,name.Length-1);
            foreach (string part in name.Split('/'))
                if (part.Length==0 || part.EndsWith(".") || part.EndsWith(" ") ||
                    part.IndexOfAny(Path.GetInvalidFileNameChars())>=0 || Reserved.IsMatch(part))
                    throw new InvalidDataException("Invalid path in archive.");
            return name;
        }
        static string Digest(Stream input) {
            using (var h=SHA256.Create()) return BitConverter.ToString(h.ComputeHash(input)).Replace("-","").ToLowerInvariant();
        }
        static string HashFile(string path) { using(var f=File.OpenRead(path)) return Digest(f); }
        static void CheckImage(string exe) {
            using(var f=File.OpenRead(exe))
            using(var b=new BinaryReader(f)) {
                if (f.Length<128 || b.ReadUInt16()!=0x5a4d) throw new InvalidDataException("Expected a Windows executable.");
                f.Position=60; int pos=b.ReadInt32();
                if (pos<64 || pos>f.Length-26) throw new InvalidDataException("Invalid executable header.");
                f.Position=pos;
                if(b.ReadUInt32()!=0x4550 || b.ReadUInt16()!=0x8664) throw new InvalidDataException("Only Windows x64 builds are supported.");
                f.Position=pos+22;
                ushort flags=b.ReadUInt16();
                if ((flags & 0x2002)!=2 || b.ReadUInt16()!=0x20b) throw new InvalidDataException("Expected a Windows x64 program.");
            }
        }
        public static RuntimeBuild Open(string app, string id) {
            if(id=="builtin")return new RuntimeBuild {Id=id,Root=app,Name="Kestrel "+Brand.Version,FileName=Brand.Exe};
            if(!Regex.IsMatch(id,@"\A(?:[a-f0-9]{32}|[a-zA-Z0-9_-]{1,40}-[a-f0-9]{10})\z"))throw new InvalidDataException("Invalid build identifier.");
            string parent=Library(app),root=Path.Combine(parent,id);
            NoLink(parent);NoLink(root);
            return ReadInstall(app,id,root,null);
        }
        static RuntimeBuild ReadInstall(string app,string id,string slot,string overrideRoot){
            NoLink(slot);
            bool linked=File.Exists(Path.Combine(slot,".link"));
            var root=overrideRoot??(linked?ExternalPath(app,File.ReadAllText(Path.Combine(slot,".link"))):slot);
            NoLink(root);NoLink(Path.Combine(root,"bin"));
            var records=linked&&!File.Exists(Path.Combine(root,".managed-version"))?slot:root;
            if(linked&&records!=slot&&File.ReadAllText(Path.Combine(root,".managed-version"))!=id)
                throw new IOException("Folder belongs to a different build.");
            string[] parts=File.ReadAllLines(Path.Combine(records,".target"));
            if(parts.Length!=3 || !Regex.IsMatch(parts[1],@"\A(larp|kestrel)\.exe\z") ||
               !Regex.IsMatch(parts[2],@"\A[a-f0-9]{64}\z")) throw new InvalidDataException("Invalid build record.");
            var build=new RuntimeBuild {Id=id,Root=root,Name=parts[0],FileName=parts[1],Hash=parts[2]};
            build.Linked=linked;
            var track=Path.Combine(records,".source");
            if(File.Exists(track)){
                var v=File.ReadAllLines(track);
                if(v.Length!=3)throw new InvalidDataException("Invalid update record.");
                build.Vendor=v[0];build.Tag=v[1];build.Asset=v[2];
            }
            NoLink(build.Exe);
            return build;
        }
        public static void Verify(RuntimeBuild b) {
            if(b.BuiltIn)return;
            NoLink(b.Root);NoLink(Path.Combine(b.Root,"bin"));NoLink(b.Exe);
            if(HashFile(b.Exe)!=b.Hash)throw new InvalidDataException("The selected runtime has changed. Import a fresh release ZIP.");
        }
        public static string LoadId(string app) {
            var path=Path.Combine(app,"active-build.txt");
            return File.Exists(path)?File.ReadAllText(path).Trim():"builtin";
        }
        public static void Select(string app, RuntimeBuild build) {
            Verify(build);
            File.WriteAllText(Path.Combine(app,"active-build.txt"),build.Id,new UTF8Encoding(false));
        }
        public static IEnumerable<RuntimeBuild> All(string app) {

            if(!Directory.Exists(Library(app)))yield break;
            NoLink(Library(app));
            foreach(string path in Directory.GetDirectories(Library(app))) {
                RuntimeBuild b;
                try {b=Open(app,Path.GetFileName(path));}
                catch(IOException){continue;}
                catch(InvalidDataException){continue;}
                catch(UnauthorizedAccessException){continue;}
                yield return b;
            }
        }
        public static RuntimeBuild Import(string app, string zipPath, string label=null,BuildSource vendor=null,string assetName=null) {
            using(var file=File.OpenRead(zipPath))
            using(var zip=new ZipArchive(file,ZipArchiveMode.Read,false)) {
                if(zip.Entries.Count>20000)throw new InvalidDataException("Too many files in this archive.");
                string runtime=null;
                var files=new Dictionary<string,ZipArchiveEntry>(StringComparer.OrdinalIgnoreCase);
                long total=0;
                foreach(var e in zip.Entries) {
                    var path=EntryName(e.FullName);
                    if(e.Name.Length==0)continue;
                    if(files.ContainsKey(path))throw new InvalidDataException("Duplicate file paths in this ZIP.");
                    files.Add(path,e);
                    if(e.Length<0 || e.Length>Limit-total)throw new InvalidDataException("Archive exceeds the 4 GiB import limit.");
                    total+=e.Length;
                    if(!Engine.IsMatch(path))continue;
                    if(runtime!=null)throw new InvalidDataException("This ZIP contains multiple runtimes. Choose a single release.");
                    runtime=path;
                }
                if(runtime==null)throw new InvalidDataException("Choose a Windows release ZIP with bin/larp.exe or bin/kestrel.exe. Source code and installers cannot be run as builds.");
                string prefix=runtime.Substring(0,runtime.Length - (4 + Path.GetFileName(runtime).Length));
                string name=label ?? Path.GetFileNameWithoutExtension(zipPath);
                string exe=Path.GetFileName(runtime).ToLowerInvariant();
                string slug=Regex.Replace(name.Split('·')[0],"[^a-zA-Z0-9]+","-").Trim('-');
                if(slug.Length==0)slug="Build";
                string id=slug.Substring(0,Math.Min(40,slug.Length))+"-"+Guid.NewGuid().ToString("N").Substring(0,10),parent=EnsureLibrary(app);
                Directory.CreateDirectory(parent);NoLink(parent);
                string stage=Path.Combine(parent,".import-"+id);
                if(Directory.Exists(stage))throw new IOException("Import folder already exists.");
                Directory.CreateDirectory(stage);
                try {
                    byte[] buffer=new byte[131072];
                    foreach(var item in files) {
                        if(!item.Key.StartsWith(prefix,StringComparison.OrdinalIgnoreCase))continue;
                        string relative=item.Key.Substring(prefix.Length);
                        if(Regex.IsMatch(relative,@"^(?:\.target|\.publisher|\.source|\.link|\.managed-version|game-dir\.txt|build-options\.ini|active-build\.txt|cache|data|logs|Imported Builds)(?:/|$)",RegexOptions.IgnoreCase))continue;
                        string dest=Path.GetFullPath(Path.Combine(stage,relative.Replace('/','\\')));
                        if(!dest.StartsWith(stage+"\\",StringComparison.OrdinalIgnoreCase))throw new InvalidDataException("Invalid runtime file path.");
                        Directory.CreateDirectory(Path.GetDirectoryName(dest));
                        using(var src=item.Value.Open())
                        using(var dst=new FileStream(dest,FileMode.CreateNew,FileAccess.Write,FileShare.None)) {
                            int n;long left=item.Value.Length;
                            while((n=src.Read(buffer,0,buffer.Length))>0) {
                                if(n>left)throw new InvalidDataException("Entry size mismatch.");
                                dst.Write(buffer,0,n);left-=n;
                            }
                            if(left!=0)throw new InvalidDataException("Truncated entry.");
                        }
                    }
                    var original=FindLauncher(stage);
                    if(original!=null)File.WriteAllLines(Path.Combine(stage,".publisher"),new[]{Path.GetFileName(original),HashFile(original)});
                    var program=Path.Combine(stage,"bin",exe);
                    CheckImage(program);
                    var hash=HashFile(program);
                    File.WriteAllLines(Path.Combine(stage,".target"),new[]{name,exe,hash});
                    if(vendor!=null)Track(stage,vendor,vendor.Version,assetName);
                    Directory.Move(stage,Path.Combine(parent,id));
                    return Open(app,id);
                } finally {
                    if(Directory.Exists(stage) && Path.GetDirectoryName(Path.GetFullPath(stage))==Path.GetFullPath(parent)
                       && Path.GetFileName(stage)==".import-"+id) Directory.Delete(stage,true);
                }
            }
        }
    }


    internal class ReleaseAsset {
        public string name {get;set;} public string browser_download_url {get;set;} public string digest {get;set;}
        public long size {get;set;}
        public override string ToString(){return name+"  ·  "+(size/1048576)+" MB";}
    }
    internal class ReleaseInfo {
        public bool draft {get;set;} public bool prerelease {get;set;}
        public string tag_name {get;set;}
        public ReleaseAsset[] assets {get;set;}
    }
    internal class BuildSource {
        public string Name,Url,Version;
        public bool Community {get{return Url.StartsWith("https://fluxer.com/");}}
        public string Current="Unchecked";
        public const int PageSize=10;
        public override string ToString(){return Name+"   ·   "+Version;}
        public static List<BuildSource> Catalog(){
            var list=new List<BuildSource>();
            using(var f=new StreamReader(typeof(BuildSource).Assembly.GetManifestResourceStream("amd-library.txt"))){
                string line;
                while((line=f.ReadLine())!=null){
                    var a=line.Split('|');
                    list.Add(new BuildSource{Name=a[0],Url=a[1],Version=a[2]});
                }
            }
            return list;
        }
        public string Repo {
            get {
                var m=Regex.Match(Url,@"^https://(github\.com|git\.gtahub\.st)/([\w.-]+/[\w.-]+)(?:/releases)?/?$");
                if(!m.Success || m.Groups[2].Value.Split('/').Any(v=>v=="."||v==".."))throw new InvalidDataException("Choose a GitHub or GTAHub repository link.");
                return m.Groups[2].Value;
            }
        }
        static HttpWebResponse Fetch(string url,bool package=false){
            bool fromHub=false;
            ServicePointManager.SecurityProtocol |= SecurityProtocolType.Tls12;
            for(int i=0;i<6;i++){
                var uri=new Uri(url);
                if(uri.Scheme!="https" || !uri.IsDefaultPort || uri.UserInfo!="" ||
                    !(package && fromHub && uri.Host=="lucia.best") &&
                    !new[]{"github.com","api.github.com","git.gtahub.st","release-assets.githubusercontent.com","objects.githubusercontent.com"}.Contains(uri.Host))
                    throw new InvalidDataException("Unrecognized release host.");
                var req=(HttpWebRequest)WebRequest.Create(uri);
                req.UserAgent="Kestrel-Builds";req.Timeout=20000;req.ReadWriteTimeout=30000;req.AllowAutoRedirect=false;
                var r=(HttpWebResponse)req.GetResponse();
                if(r.StatusCode==HttpStatusCode.OK)return r;
                fromHub=uri.Host=="git.gtahub.st";
                using(r){url=new Uri(uri,r.Headers["Location"]).AbsoluteUri;}
            }
            throw new IOException("Too many redirects.");
        }
        T Read<T>(string suffix){
            string repo=Repo;
            string api=Url.StartsWith("https://github.com/")?"https://api.github.com":"https://git.gtahub.st/api/v1";
            using(var r=Fetch(api+"/repos/"+repo+"/releases"+suffix))
            using(var input=new StreamReader(r.GetResponseStream())){
                var buf=new char[2000000];int n=input.ReadBlock(buf,0,buf.Length);
                if(n==buf.Length)throw new IOException("Release metadata too large.");
                return new JavaScriptSerializer().Deserialize<T>(new string(buf,0,n));
            }
        }
        static bool Published(ReleaseInfo info){
            return info!=null && !info.draft && !string.IsNullOrWhiteSpace(info.tag_name) && !info.tag_name.Any(char.IsControl);
        }
        public ReleaseInfo Latest(){
            var info=Read<ReleaseInfo>("/latest");
            if(!Published(info))throw new IOException("No published release.");
            return info;
        }
        public ReleaseInfo[] History(int page){
            if(page<1)throw new ArgumentOutOfRangeException("page");
            string size=Url.StartsWith("https://github.com/")?"per_page":"limit";
            return Read<ReleaseInfo[]>("?"+size+"="+PageSize+"&page="+page).Where(Published).ToArray();
        }
        public ReleaseAsset[] Packages(ReleaseInfo info){
            string repo=Repo;
            string prefix=new Uri(Url).GetLeftPart(UriPartial.Authority)+"/"+repo+"/releases/download/";
            return (info.assets??new ReleaseAsset[0]).Where(a=>a!=null && a.size>0 && a.size<=4294967296L &&
                a.browser_download_url!=null && a.browser_download_url.StartsWith(prefix,StringComparison.OrdinalIgnoreCase) &&
                !string.IsNullOrEmpty(a.name) && !a.name.Any(char.IsControl) && Regex.IsMatch(a.name,@"\.zip$",RegexOptions.IgnoreCase) &&
                !Regex.IsMatch(a.name,@"source|add[-_]?on|linux|update|install|symbols|[-_]arc[-_]|[-_]arm64|[-_]src\b",RegexOptions.IgnoreCase))
                .OrderByDescending(a=>a.name.ToLowerInvariant().Contains("amd")).ThenByDescending(a=>a.name.ToLowerInvariant().Contains("full")).ToArray();
        }
        public RuntimeBuild Download(string app,ReleaseAsset a){
            var temp=Path.Combine(app,Guid.NewGuid().ToString("N")+".part");
            try {
                using(var r=Fetch(a.browser_download_url,true))
                using(var input=r.GetResponseStream())
                using(var file=new FileStream(temp,FileMode.CreateNew,FileAccess.ReadWrite,FileShare.None)){
                    byte[] buf=new byte[131072];int n;
                    while((n=input.Read(buf,0,buf.Length))>0){
                        if(file.Length+n>a.size)throw new InvalidDataException("Unexpected download size.");
                        file.Write(buf,0,n);
                    }
                    if(file.Length!=a.size)throw new InvalidDataException("Incomplete download.");
                    file.Position=0;
                    using(var h=SHA256.Create()){
                        var digest="sha256:"+BitConverter.ToString(h.ComputeHash(file)).Replace("-","").ToLowerInvariant();
                        if(!string.IsNullOrEmpty(a.digest)&&!digest.Equals(a.digest,StringComparison.OrdinalIgnoreCase))throw new InvalidDataException("Download checksum mismatch.");
                    }
                }
                return RuntimeLibrary.Import(app,temp,Name+" "+Version+" · "+a.name,this,a.name);
            } finally {if(File.Exists(temp))File.Delete(temp);}
        }
    }


    internal class BuildOption {
        public string Key, Value; public bool Changed;
        public string[] Choices;
        public Dictionary<string,string> Flags=new Dictionary<string,string>();
        public override string ToString(){return Key.Replace('_',' ');}
        static string Read(string path){
            return File.Exists(path)&&new FileInfo(path).Length<=524288 ? File.ReadAllText(path) : "";
        }
        public static List<BuildOption> Detect(RuntimeBuild b){
            var dir=Path.GetDirectoryName(b.Exe);
            string script=Read(Path.Combine(dir,"launch.ps1"));
            var map=new Dictionary<string,BuildOption>();
            foreach(string file in new[]{Path.Combine(dir,"options.shipped.ini"),Path.Combine(b.Root,"options.ini"),Path.Combine(b.Root,"build-options.ini")}){
                foreach(Match m in Regex.Matches(Read(file),@"(?im)^[ \t]*([a-z0-9_]+)[ \t]*=[ \t]*([\w.,-]*)(?:[ \t]*[;#].*)?[ \t]*\r?$")){
                    var key=m.Groups[1].Value.ToLowerInvariant();
                    if(file.EndsWith("build-options.ini")&&!map.ContainsKey(key))continue;
                    map[key]=new BuildOption{Key=key,Changed=file.EndsWith("build-options.ini"),Value=m.Groups[2].Value.ToLowerInvariant()};
                }
            }
            var result=new List<BuildOption>();
            foreach(var o in map.Values){
                string opt=@"\$opt\['"+o.Key+@"'\]";
                var values=Regex.Match(script,opt+@" -notin ((?:'[\w.-]*',? *)+)");
                if(values.Success)o.Choices=Regex.Matches(values.Groups[1].Value,@"'([\w.-]*)'").Cast<Match>().Select(m=>m.Groups[1].Value).ToArray();
                if(o.Key=="stream_budget"&&script.Contains("'--stream-budget', $opt['stream_budget']")){result.Add(o);continue;}
                if(o.Key=="keyboard_mouse"&&script.Contains("$env:SAS_KBM")&&script.Contains("$env:LARP_MNK")&&o.Choices!=null){
                    o.Choices=new[]{"sas","darner","off"};
                    if(o.Value=="")o.Value=map.ContainsKey("darner_mouse")&&map["darner_mouse"].Value=="on"?"darner":"sas";
                    o.Flags["off"]="SAS_KBM=0";o.Flags["darner"]="LARP_MNK=1";result.Add(o);continue;
                }
                if(o.Choices==null){
                    if(o.Key=="compile_threads")o.Choices=new[]{"default","low","medium","high","max"}.Concat(Enumerable.Range(1,32).Select(x=>x.ToString())).ToArray();
                    else if(o.Key=="pipeline_wait")o.Choices=new[]{"full"}.Concat(Enumerable.Range(1,99).Select(x=>x.ToString())).ToArray();
                    else continue;
                }
                foreach(Match m in Regex.Matches(script,@"(?m)^[ \t]*(?:else)?if \("+opt+@" -(eq|ne) '([\w.-]+)'\) \{ ([^\r\n{}]+) \}\r?$")){
                    var assignments=m.Groups[3].Value.Split(';');
                    foreach(string part in assignments){
                        var flag=Regex.Match(part.Trim(),@"^\$env:((?:LARP|SAS|VICTORY)_[A-Z0-9_]+) = (?:'([\w.-]+)'|("+opt+@"))$");
                        if(!flag.Success||Regex.IsMatch(flag.Groups[1].Value,@"(_PATH|_DIR|_DLL|_EXE)$"))continue;
                        foreach(string c in o.Choices){
                            if((c==m.Groups[2].Value)!=(m.Groups[1].Value=="eq"))continue;
                            string pair=flag.Groups[1].Value+"="+(flag.Groups[3].Success?c:flag.Groups[2].Value);
                            o.Flags[c]=(o.Flags.ContainsKey(c)?o.Flags[c]+";":"")+pair;
                        }
                    }
                }
                if(o.Flags.Count>0 && o.Choices.Contains(o.Value))result.Add(o);
            }
            return result;
        }
        public static ProcessStartInfo Prepare(RuntimeBuild b,string game,List<BuildOption> opts){
            RuntimeLibrary.Verify(b);
            if(!File.Exists(game)||!Path.GetFileName(game).Equals(Brand.TitleExe,StringComparison.OrdinalIgnoreCase))throw new IOException("Choose "+Brand.TitleExe+" for this build.");
            var psi=new ProcessStartInfo(b.Exe,"run \""+game+"\" --execute"){WorkingDirectory=b.Root,UseShellExecute=false,CreateNoWindow=true,RedirectStandardOutput=true,RedirectStandardError=true};
            var env=psi.EnvironmentVariables;
            foreach(string k in env.Keys.Cast<string>().ToArray())if(Regex.IsMatch(k,@"^(LARP|KESTREL|SAS|VICTORY)_",RegexOptions.IgnoreCase))env.Remove(k);

            foreach(string d in new[]{"logs","cache","data"})Directory.CreateDirectory(Path.Combine(b.Root,d));
            foreach(string d in new[]{"cache","data"})env["LARP_"+d.ToUpperInvariant()+"_DIR"]=Path.Combine(b.Root,d);
            foreach(string d in new[]{"fsr","dlss","xess"}){
                string path=Path.Combine(b.Root,"bin",d);
                if(Directory.Exists(path))env["LARP_"+d.ToUpperInvariant()+"_PATH"]=path;
            }
            foreach(var o in opts.Where(x=>x.Changed)){
                if(o.Key=="stream_budget"){
                    if(o.Value=="default")continue;
                    if(!Regex.IsMatch(o.Value,@"\A[1-9][0-9]{0,6}\z"))throw new IOException("Stream budget must be default or a positive number of MB.");
                    psi.Arguments+=" --stream-budget "+o.Value;continue;
                }
                if(!o.Flags.ContainsKey(o.Value))continue;
                foreach(var pair in o.Flags[o.Value].Split(';')){
                    var kv=pair.Split('=');env[kv[0]]=kv[1];
                }
            }
            psi.Arguments+=" --";
            return psi;
        }
    }


    public partial class LauncherWindow {
        bool _importing;
        Process _otherProcess;
        List<BuildSource> _sources=BuildSource.Catalog();
        BuildSource _source;
        ReleaseAsset[] _assets=new ReleaseAsset[0];
        RuntimeBuild _other;
        List<BuildOption> _otherOptions;
        string _otherGame="",_notice="Choose a project to check its latest release.";
        void RefreshLibrary(){if(_page=="builds")Show("builds");}
        void PickOther(RuntimeBuild b){
            RuntimeLibrary.Select(_appDir,b);
            var detected=BuildOption.Detect(b);
            _other=b;_group=0;_otherOptions=detected;
            var file=IOPath.Combine(b.Root,"game-dir.txt");
            _otherGame=File.Exists(file)?IOPath.Combine(File.ReadAllText(file).Trim(),Brand.TitleExe):"";
        }
        void StoreOther(){
            File.WriteAllLines(IOPath.Combine(_other.Root,"build-options.ini"),_otherOptions.Where(x=>x.Changed).Select(o=>o.Key+" = "+o.Value));
            if(_otherGame!="")File.WriteAllText(IOPath.Combine(_other.Root,"game-dir.txt"),IOPath.GetDirectoryName(_otherGame));
        }
        ReleaseInfo[] _history;
        int _historyPage;
        string _scanStatus="";
        void SelectRelease(ReleaseInfo info){
            _history=null;_assetIndex=0;
            _source.Version=info.tag_name;
            _assets=_source.Packages(info);
            _notice=_assets.Length==0?"No standalone Windows ZIP. Try another version.":(info.prerelease?"Pre-release selected.":"Release selected.");
            RefreshLibrary();
        }
        async void CheckAllSources(){
            if(_importing)return;
            _picker=true;_history=null;_importing=true;
            var projects=_sources.Where(x=>!x.Community).ToList();
            int failed=0,done=0;
            try{
                foreach(var s in projects)s.Current="Checking…";
                _scanStatus="Checking releases…";RefreshLibrary();
                for(int i=0;i<projects.Count;i+=3){
                    await Task.WhenAll(projects.Skip(i).Take(3).Select(async s=>{
                        try{var latest=await Task.Run(()=>s.Latest());s.Current=latest.tag_name;_checkedReleases[s.Url]=latest;}
                        catch(Exception){s.Current="Unavailable";failed++;}
                        done++;
                    }));
                    _scanStatus=done+" / "+projects.Count+" checked · "+failed+" unavailable";
                    RefreshLibrary();
                }
            }finally{_importing=false;RefreshLibrary();}
        }
        async void CheckSource(BuildSource s,int page=0){
            if(_importing)return;
            _source=s;_assetIndex=0;_picker=false;_assets=new ReleaseAsset[0];_history=null;
            s.Version="";
            if(s.Community){_notice="Community link only. Use Import ZIP for a compatible Windows package.";RefreshLibrary();return;}
            _importing=true;_notice="Checking "+s.Name+"…";RefreshLibrary();
            try{
                if(page==0){
                    var info=await Task.Run(()=>s.Latest());
                    s.Current=info.tag_name;_checkedReleases[s.Url]=info;
                    SelectRelease(info);
                }else{
                    _history=await Task.Run(()=>s.History(page));_historyPage=page;
                    _notice=_history.Length==0?"No more releases.":"Choose a version";
                }
            }catch(Exception e){
                if(page==0)s.Current="Unavailable";
                _notice="Could not check release. "+e.Message;
            }finally{_importing=false;RefreshLibrary();}
        }
        async void AddOther(ReleaseAsset asset){
            if(_importing||_otherProcess!=null)return;
            string path=null;
            var source=_source;
            if(asset==null){
                var picker=new Microsoft.Win32.OpenFileDialog{Filter="Windows ZIP|*.zip"};
                if(picker.ShowDialog(this)!=true)return;
                path=picker.FileName;
            }else if(MessageBox.Show(this,source.Url+"\n"+source.Version+"   /   "+asset.name+"\n\nDownload and import this ZIP? Nothing runs until you click Run build.",Brand.Name,MessageBoxButton.YesNo)!=MessageBoxResult.Yes)return;
            _importing=true;_notice=asset==null?"Importing…":"Downloading and inspecting "+asset.name+"…";RefreshLibrary();
            try{
                var b=await Task.Run(()=>asset==null?RuntimeLibrary.Import(_appDir,path):source.Download(_appDir,asset));
                PickOther(b);
                _notice="Imported "+b.DisplayName;
            }catch(Exception e){_notice="Import failed. "+e.Message;}
            finally{_importing=false;RefreshLibrary();}
        }
        void RunOther(){
            if(_running!=null||_otherProcess!=null||_importing){Message("Wait for the current game or import to finish.");return;}
            try{
                var b=_other;
                var psi=BuildOption.Prepare(b,_otherGame,_otherOptions);
                if(MessageBox.Show(this,"Run "+b.Label+"?\n"+b.Exe+"\n\nThis third-party program and its DLLs run with your Windows account permissions. Only run builds you trust.",Brand.Name,MessageBoxButton.YesNo,MessageBoxImage.Warning,MessageBoxResult.No)!=MessageBoxResult.Yes)return;
                StoreOther();
                StartOther(b,psi);
            }catch(Exception e){Message(e.Message);}
        }
        void StartOther(RuntimeBuild b,ProcessStartInfo psi){
            RuntimeLibrary.Verify(b);
            var log=IOPath.Combine(b.Root,"logs","play.log");
            File.WriteAllText(log,b.Label+Environment.NewLine);
            var proc=new Process{StartInfo=psi};
            DataReceivedEventHandler write=delegate(object sender,DataReceivedEventArgs e){
                if(e.Data!=null)try{lock(_logLock)File.AppendAllText(log,e.Data+Environment.NewLine);}catch(IOException){}catch(UnauthorizedAccessException){}
            };
            proc.OutputDataReceived+=write;proc.ErrorDataReceived+=write;
            proc.Start();_otherProcess=proc;UpdatePlayback();
            proc.BeginOutputReadLine();proc.BeginErrorReadLine();
            _notice="Running "+b.Label;RefreshLibrary();
            Task.Run(delegate{
                proc.WaitForExit();int code=proc.ExitCode;proc.Dispose();
                Dispatcher.BeginInvoke(new Action(delegate{
                    _otherProcess=null;UpdatePlayback();_notice=b.Name+" closed ("+code+"). See logs\\play.log in Build folder.";RefreshLibrary();
                }));
            });
        }
        TextBlock BuildText(string text,double size,Brush color){
            return new TextBlock{Text=text,FontSize=size,Foreground=color,TextWrapping=TextWrapping.Wrap,Margin=new Thickness(0,5,0,5),VerticalAlignment=VerticalAlignment.Center};
        }
        StackPanel BuildRow(Panel page){
            var row=new StackPanel{Orientation=Orientation.Horizontal,Margin=new Thickness(0,2,0,4)};
            page.Children.Add(row);return row;
        }


        int _group,_assetIndex;
        bool _picker;
        Border LibraryButton(string title,Action click,bool primary=false){
            var t=BuildText(title,14,primary?Pal.B("#190e26"):Pal.Text);
            t.TextWrapping=TextWrapping.NoWrap;t.TextTrimming=TextTrimming.CharacterEllipsis;t.ToolTip=title;
            t.FontFamily=Pal.Semi;t.HorizontalAlignment=HorizontalAlignment.Center;
            var b=new Border{Child=t,Height=40,CornerRadius=new CornerRadius(12),Cursor=System.Windows.Input.Cursors.Hand,
                Background=primary?(Brush)SunsetBrush():Pal.B("#462D2547"),BorderBrush=Pal.B("#50EACAE9"),BorderThickness=new Thickness(primary?0:1)};
            b.MouseEnter+=delegate{b.Opacity=.8;};b.MouseLeave+=delegate{b.Opacity=1;};
            b.MouseLeftButtonUp+=(s,e)=>{e.Handled=true;click();};
            return b;
        }
        TextBlock Overline(string text){
            var t=BuildText(text,12,Pal.Green);t.FontFamily=Pal.Semi;t.Margin=new Thickness(0,8,0,9);return t;
        }
        static int Section(string key){
            if(Regex.IsMatch(key,"mouse|keyboard|bindings|prompts|phone"))return 2;
            if(Regex.IsMatch(key,"pipeline|compile|heap|wave|thread|cpu|discard|join|gpu_debug"))return 1;
            return 0;
        }
        static string Pretty(string text){
            return System.Globalization.CultureInfo.InvariantCulture.TextInfo.ToTitleCase(text.Replace('_',' ')).Replace("Fsr","FSR").Replace("Fg","FG").Replace("Gpu","GPU").Replace("Cpu","CPU").Replace("Taa","TAA");
        }
        void ChooseGame(){
            var dlg=new Microsoft.Win32.OpenFileDialog{Filter="Game|"+Brand.TitleExe};
            if(dlg.ShowDialog(this)==true){_otherGame=dlg.FileName;StoreOther();RefreshLibrary();}
        }
        UIElement SettingLine(BuildOption o){
            var row=new DockPanel{Height=40,Margin=new Thickness(12,0,12,0)};
            var line=new Border{Child=row,CornerRadius=new CornerRadius(8),BorderBrush=Pal.B("#33F4E0EF"),BorderThickness=new Thickness(0,0,0,1)};
            line.MouseEnter+=delegate{line.Background=Pal.B("#352F2447");};
            line.MouseLeave+=delegate{line.Background=Brushes.Transparent;};
            var label=BuildText(Pretty(o.Key),15,Pal.Text);DockPanel.SetDock(label,Dock.Left);row.Children.Add(label);
            var value=new Grid{Width=212,HorizontalAlignment=HorizontalAlignment.Right};
            row.Children.Add(value);
            if(o.Choices==null){
                var box=Box(o.Changed?o.Value:"default");box.Height=30;box.Width=160;
                box.LostFocus+=delegate{
                    if(Regex.IsMatch(box.Text,@"\A(default|[1-9][0-9]{0,6})\z")){
                        o.Value=box.Text;o.Changed=o.Value!="default";StoreOther();
                    }
                    box.Text=o.Changed?o.Value:"default";
                };value.Children.Add(box);
            }else{
                var t=BuildText("",14,Pal.Muted);t.HorizontalAlignment=HorizontalAlignment.Center;t.FontFamily=Pal.Semi;
                value.Children.Add(t);
                Action<int> step=delta=>{
                    if(delta!=0){
                        int n=o.Choices.Length+1;
                        int index=o.Changed?Array.IndexOf(o.Choices,o.Value)+1:0;
                        index=(index+delta+n)%n;o.Changed=index>0;
                        if(o.Changed)o.Value=o.Choices[index-1];
                        StoreOther();
                    }
                    t.Text=o.Changed?Pretty(o.Value):"Build default";t.Foreground=o.Changed?Pal.Green:Pal.Muted;
                };
                step(0);
                foreach(int dir in new[]{-1,1}){
                    var a=(Border)Arrow(dir<0?"M 6,0 L 0,6 L 6,12":"M 0,0 L 6,6 L 0,12",()=>step(dir));
                    a.Cursor=System.Windows.Input.Cursors.Hand;a.Width=36;a.HorizontalAlignment=dir<0?HorizontalAlignment.Left:HorizontalAlignment.Right;
                    value.Children.Add(a);
                }
            }
            return line;
        }
        void RemoveImported(RuntimeBuild b){
            if(_running!=null||_otherProcess!=null||_importing)return;
            if(MessageBox.Show(this,"Move "+b.DisplayName+" to the Recycle Bin?\n\nThis includes saves, settings, cache and logs in\n"+b.Root+"\n\nYour game folder stays in place.",Brand.Name,MessageBoxButton.YesNo,MessageBoxImage.Warning,MessageBoxResult.No)!=MessageBoxResult.Yes)return;
            try{
                if(!RuntimeLibrary.Remove(_appDir,b,path=>BuildRecycle.Send(path,new System.Windows.Interop.WindowInteropHelper(this).Handle)))throw new IOException();
                _notice="Removed "+b.DisplayName;
            }catch(Exception){Message("Windows couldn’t move this build to the Recycle Bin. Press Open Imported Builds to remove it manually.");}
            RefreshLibrary();
        }
        void OriginalLauncher(bool shortcut){
            try{
                var b=_other;
                if(!shortcut&&(_running!=null||_otherProcess!=null)){Message("Close the running game or launcher first.");return;}
                RuntimeLibrary.Verify(b);
                var file=RuntimeLibrary.Original(b);
                if(file==null){Message("This package has no recognized original launcher. Check Build folder for publisher instructions.");return;}
                if(shortcut){
                    var picker=new Microsoft.Win32.SaveFileDialog{Title="Save shortcut to original launcher",InitialDirectory=Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory),FileName=b.Id+".lnk",Filter="Windows shortcut|*.lnk",DefaultExt=".lnk",OverwritePrompt=true};
                    if(picker.ShowDialog(this)!=true)return;
                    SaveShortcut(file,picker.FileName);
                    _notice="Shortcut saved.";RefreshLibrary();return;
                }
                if(MessageBox.Show(this,"Open the publisher’s launcher?\n\n"+file+"\n\nOnly run third-party software you trust. It uses its own settings.",Brand.Name,MessageBoxButton.YesNo,MessageBoxImage.Warning,MessageBoxResult.No)!=MessageBoxResult.Yes)return;
                var proc=Process.Start(new ProcessStartInfo(file){WorkingDirectory=b.Root,UseShellExecute=true});
                if(proc==null)return;
                _otherProcess=proc;UpdatePlayback();_notice="Original launcher open.";RefreshLibrary();
                Task.Run(delegate{
                    try{proc.WaitForExit();}finally{proc.Dispose();Dispatcher.BeginInvoke(new Action(delegate{
                        _otherProcess=null;UpdatePlayback();_notice="Original launcher closed.";RefreshLibrary();
                    }));}
                });
            }catch(Exception e){Message(e.Message);}
        }
        static void SaveShortcut(string file,string path){
            if(!path.EndsWith(".lnk",StringComparison.OrdinalIgnoreCase)||File.Exists(path))throw new IOException("Choose a new shortcut filename.");
            dynamic shell=Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell"));
            dynamic link=shell.CreateShortcut(path);
            link.TargetPath=file;link.WorkingDirectory=IOPath.GetDirectoryName(file);link.Save();
        }
        UIElement BuildLibraryPage(){
            var page=new DockPanel{Margin=new Thickness(0),IsEnabled=!_importing&&_otherProcess==null};
            List<RuntimeBuild> builds;
            try{RuntimeLibrary.EnsureLibrary(_appDir);builds=RuntimeLibrary.All(_appDir).ToList();}
            catch(Exception e){return BuildText("Could not read Imported Builds. "+e.Message,15,Pal.Amber);}
            if(_other!=null&&!builds.Any(x=>x.Id==_other.Id))_other=null;
            if(_other==null&&builds.Count>0){
                try{var id=RuntimeLibrary.LoadId(_appDir);PickOther(builds.FirstOrDefault(b=>b.Id==id)??builds[0]);}
                catch(Exception e){_notice=e.Message;}
            }
            var side=new DockPanel{Width=370,Background=Pal.B("#CD110E22")};RoundClip(side,18);
            DockPanel.SetDock(side,Dock.Left);page.Children.Add(side);
            var top=new StackPanel{Margin=new Thickness(24,18,24,0)};DockPanel.SetDock(top,Dock.Top);side.Children.Add(top);
            top.Children.Add(Heading("Build library",29));
            top.Children.Add(Overline("WINDOWS    /    AMD     ·     "+_sources.Count+" PROJECTS"));
            var select=LibraryButton(_picker?"Close list     ⌃":(_source==null?"Browse releases":_source.Name+"    "+_source.Version)+"     ⌄",delegate{if(_importing)return;_picker=!_picker;RefreshLibrary();});
            top.Children.Add(select);
            var scans=BuildRow(top);
            var scan=TextButton("Check projects",delegate{CheckAllSources();});
            scan.Margin=new Thickness(0,0,15,0);scans.Children.Add(scan);
            scans.Children.Add(TextButton("Update all",delegate{UpdateBuilds(builds,true);}));
            var link=TextButton("+ Link folder",delegate{LinkFolder(null);});link.Margin=new Thickness(15,0,0,0);scans.Children.Add(link);
            var list=new StackPanel{Margin=new Thickness(24,6,24,8)};
            var open=LibraryButton("Open Imported Builds",delegate{try{OpenExplorer(RuntimeLibrary.EnsureLibrary(_appDir));}catch(Exception e){Message(e.Message);}});
            open.Margin=new Thickness(24,0,24,14);open.ToolTip="Each folder includes that build’s saves and settings.";
            DockPanel.SetDock(open,Dock.Bottom);side.Children.Add(open);
            if(_picker){
                if(_scanStatus!="")list.Children.Add(BuildText(_scanStatus,12,Pal.Muted));
                foreach(var src in _sources){
                    var b=LibraryButton(src.Name+"    ·    "+(src.Community?"Community":src.Current),()=>CheckSource(src));
                    b.ToolTip=src.Url;b.Margin=new Thickness(0,0,0,4);list.Children.Add(b);
                }
            }else{
                if(_source!=null){
                    var links=BuildRow(top);
                    if(!_source.Community){
                        links.Children.Add(TextButton("Latest",delegate{CheckSource(_source);}));
                        var versions=TextButton("All versions",delegate{CheckSource(_source,1);});
                        versions.Margin=new Thickness(16,0,0,0);links.Children.Add(versions);
                    }
                    var site=TextButton("Project page  ↗",delegate{Process.Start(new ProcessStartInfo(_source.Url){UseShellExecute=true});});
                    site.Margin=new Thickness(16,0,0,0);links.Children.Add(site);links.Margin=new Thickness(4,12,0,8);
                    if(_assets.Length>0){
                        var a=_assets[_assetIndex];
                        var file=BuildText(a.name,13,Pal.Muted);file.ToolTip=a.name;file.TextTrimming=TextTrimming.CharacterEllipsis;file.TextWrapping=TextWrapping.NoWrap;list.Children.Add(file);
                        if(_assets.Length>1)list.Children.Add(TextButton("Next ZIP    "+(_assetIndex+1)+" / "+_assets.Length+"    ›",delegate{_assetIndex=(_assetIndex+1)%_assets.Length;RefreshLibrary();}));
                        var dl=LibraryButton("Download    ·    "+(a.size/1048576)+" MB",()=>AddOther(a));dl.Margin=new Thickness(0,7,0,0);list.Children.Add(dl);
                    }
                }
                var notice=BuildText(_notice,12,Pal.Muted);notice.MaxHeight=40;notice.ToolTip=_notice;list.Children.Add(notice);
                if(_history!=null){
                    var nav=BuildRow(list);
                    if(_historyPage>1)nav.Children.Add(TextButton("‹ Newer    ",(sender,args)=>CheckSource(_source,_historyPage-1)));
                    if(_history.Length>=BuildSource.PageSize)nav.Children.Add(TextButton("Older ›",(sender,args)=>CheckSource(_source,_historyPage+1)));
                    foreach(var release in _history){
                        var label=release.tag_name+(release.prerelease?" · Preview":"");
                        var row=LibraryButton(label,()=>SelectRelease(release));
                        row.ToolTip=label;row.Margin=new Thickness(0,0,0,4);list.Children.Add(row);
                    }
                }else{
                    list.Children.Add(Overline("INSTALLED    /    "+builds.Count));
                    foreach(var item in builds){
                        var active=_other!=null&&item.Id==_other.Id;
                        var entry=LibraryButton((active?"●    ":"")+item.DisplayName+UpdateBadge(item),delegate{try{PickOther(item);}catch(Exception e){_notice=e.Message;}RefreshLibrary();});
                        entry.ToolTip=item.Label;entry.Margin=new Thickness(0,0,0,5);
                        if(active){entry.Background=Pal.B("#473C244C");entry.BorderBrush=Pal.B("#FF89AF");}
                        var installed=new DockPanel();
                        var remove=TextButton(item.Linked?"Unlink":"Remove",delegate{if(item.Linked)UnlinkFolder(item);else RemoveImported(item);});
                        remove.Foreground=Pal.B("#FFA0BA");remove.VerticalAlignment=VerticalAlignment.Center;remove.Margin=new Thickness(10,0,0,4);
                        DockPanel.SetDock(remove,Dock.Right);installed.Children.Add(remove);
                        ((TextBlock)entry.Child).TextTrimming=TextTrimming.CharacterEllipsis;((TextBlock)entry.Child).TextWrapping=TextWrapping.NoWrap;
                        installed.Children.Add(entry);list.Children.Add(installed);
                    }
                    var import=LibraryButton("+    Import ZIP",()=>AddOther(null));import.Margin=new Thickness(24,4,24,7);
                    DockPanel.SetDock(import,Dock.Bottom);side.Children.Add(import);
                }
            }
            side.Children.Add(new ScrollViewer{Content=list,VerticalScrollBarVisibility=ScrollBarVisibility.Auto});
            var main=new DockPanel{Margin=new Thickness(32,20,32,20)};page.Children.Add(main);
            var head=new StackPanel();DockPanel.SetDock(head,Dock.Top);main.Children.Add(head);
            head.Children.Add(Overline(_other==null?"GET STARTED":"SELECTED BUILD     /     "+_otherOptions.Count+" SETTINGS"));
            var titleRow=new DockPanel();
            if(RuntimeLibrary.HasLauncher(_other)){
                var original=LibraryButton("Open original launcher",delegate{OriginalLauncher(false);});original.Width=178;
                var shortcut=TextButton("Create shortcut",delegate{OriginalLauncher(true);});shortcut.VerticalAlignment=VerticalAlignment.Center;
                shortcut.Margin=new Thickness(12,0,0,0);DockPanel.SetDock(shortcut,Dock.Right);titleRow.Children.Add(shortcut);
                DockPanel.SetDock(original,Dock.Right);titleRow.Children.Add(original);
            }
            var title=Heading(_other==null?"Choose your build":_other.DisplayName,30);
            title.TextTrimming=TextTrimming.CharacterEllipsis;title.ToolTip=_other==null?"":_other.Label;
            titleRow.Children.Add(title);head.Children.Add(titleRow);
            if(_other==null){
                head.Children.Add(BuildText("Choose a project on the left or import a Windows release ZIP.\nCompatible packages contain bin/larp.exe or bin/kestrel.exe.",16,Pal.Text));
                return page;
            }
            UpdateControls(head,_other);
            var path=BuildText(_otherGame==""?"Choose the game executable once for this build.":_otherGame,14,Pal.Muted);
            path.TextTrimming=TextTrimming.CharacterEllipsis;path.TextWrapping=TextWrapping.NoWrap;path.ToolTip=_otherGame;head.Children.Add(path);
            var tabs=BuildRow(head);tabs.Margin=new Thickness(0,10,0,8);
            for(int i=0;i<3;i++){
                int group=i;
                var tab=LibraryButton(new[]{"Graphics","Performance","Controls"}[i],delegate{_group=group;RefreshLibrary();});
                tab.Width=135;tab.Margin=new Thickness(0,0,10,0);
                tab.BorderThickness=new Thickness(0,0,0,3);tab.CornerRadius=new CornerRadius(9);
                tab.Background=i==_group?Pal.B("#483F2647"):Brushes.Transparent;tab.BorderBrush=i==_group?(Brush)SunsetBrush():Pal.Line;tabs.Children.Add(tab);
            }
            var actions=new StackPanel{Orientation=Orientation.Horizontal,Margin=new Thickness(0,14,0,0)};DockPanel.SetDock(actions,Dock.Bottom);main.Children.Add(actions);
            var run=LibraryButton(_otherProcess!=null?"Running":_otherGame==""?"Choose game":"Run build     ▶",delegate{if(_otherGame=="")ChooseGame();else RunOther();},true);
            run.Width=168;actions.Children.Add(run);
            if(_otherGame!=""){var game=LibraryButton("Change game",ChooseGame);game.Width=130;game.Margin=new Thickness(12,0,0,0);actions.Children.Add(game);}
            var folder=LibraryButton("Build folder",()=>OpenExplorer(_other.Root));folder.Width=118;folder.Margin=new Thickness(12,0,0,0);actions.Children.Add(folder);
            var reset=TextButton("Reset settings",delegate{foreach(var opt in _otherOptions)opt.Changed=false;StoreOther();RefreshLibrary();});reset.Margin=new Thickness(18,0,0,0);reset.VerticalAlignment=VerticalAlignment.Center;actions.Children.Add(reset);
            var options=new StackPanel();
            foreach(var o in _otherOptions.Where(x=>Section(x.Key)==_group))options.Children.Add(SettingLine(o));
            if(options.Children.Count==0)options.Children.Add(BuildText("This build exposes no supported settings in this category.",15,Pal.Muted));
            main.Children.Add(new ScrollViewer{Content=options,VerticalScrollBarVisibility=ScrollBarVisibility.Auto});
            return page;
        }
    }
}
