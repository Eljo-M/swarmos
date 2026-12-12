// SPDX-License-Identifier: MIT
// Only the signed research renderer's fixed deck can enter this operation.
// No UI activation, arbitrary path, slide show, plug-in or saved deck edits.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using System.Threading;
using System.Xml;

static partial class Host {
    static partial class Office {
        const int Power=2;
        const string Embedded="ppt/embeddings/Coverage.xlsx";
        const string Relationship="http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
        const string Content="application/vnd.openxmlformats-officedocument.";
        static string[] DeckLinks(string name,bool book,int count){
            switch(name){
                case "_rels/.rels":return new[]{"officeDocument|"+(book?"xl/workbook.xml":"ppt/presentation.xml")};
                case "xl/_rels/workbook.xml.rels":return new[]{"worksheet|worksheets/sheet1.xml","styles|styles.xml"};
                case "ppt/_rels/presentation.xml.rels":
                    return new[]{"slideMaster|slideMasters/slideMaster1.xml"}.Concat(
                        Enumerable.Range(1,count).Select(i=>"slide|slides/slide"+i+".xml")).ToArray();
                case "ppt/slideMasters/_rels/slideMaster1.xml.rels":
                    return new[]{"slideLayout|../slideLayouts/slideLayout1.xml","theme|../theme/theme1.xml"};
                case "ppt/slideLayouts/_rels/slideLayout1.xml.rels":
                    return new[]{"slideMaster|../slideMasters/slideMaster1.xml"};
                case "ppt/charts/_rels/chart1.xml.rels":return new[]{"package|../embeddings/Coverage.xlsx"};
            }
            Ensure(name.StartsWith("ppt/slides/_rels/slide",StringComparison.Ordinal));
            var link="slideLayout|../slideLayouts/slideLayout1.xml";
            return name=="ppt/slides/_rels/slide2.xml.rels"?new[]{link,"chart|../charts/chart1.xml"}:new[]{link};
        }
        static void DeckXml(ZipArchiveEntry entry,bool book,int count,Dictionary<string,string> parts){
            var settings=new XmlReaderSettings{DtdProcessing=DtdProcessing.Prohibit,XmlResolver=null,
                MaxCharactersInDocument=2*1024*1024,CloseInput=true};
            int n=0;
            var expected=new HashSet<string>(parts.Where(x=>x.Value!="").Select(x=>"/"+x.Key));
            var links=entry.FullName.EndsWith(".rels",StringComparison.Ordinal)?DeckLinks(entry.FullName,book,count):null;
            var document=new XmlDocument{XmlResolver=null};
            using(var r=XmlReader.Create(entry.Open(),settings))document.Load(r);
            bool types=entry.FullName=="[Content_Types].xml";
            var defaults=new HashSet<string>{"rels|application/vnd.openxmlformats-package.relationships+xml","xml|application/xml"};
            int formulas=0;
            foreach(XmlElement e in document.SelectNodes("//*")){
                Ensure(e.Attributes.Count<=48);
                if(links!=null){
                    if(e==document.DocumentElement){Ensure(e.LocalName=="Relationships");continue;}
                    Ensure(e.LocalName=="Relationship"&&e.ParentNode==document.DocumentElement&&e.Attributes.Count==3&&
                        n<links.Length&&e.GetAttribute("Id")=="rId"+(n+1)&&
                        e.GetAttribute("Type")+"|"+e.GetAttribute("Target")==Relationship+links[n]);
                    n++;continue;
                }
                if(types){
                    if(e==document.DocumentElement){Ensure(e.LocalName=="Types");continue;}
                    Ensure(e.ParentNode==document.DocumentElement&&e.Attributes.Count==2);
                    if(e.LocalName=="Default"){
                        Ensure(defaults.Remove(e.GetAttribute("Extension")+"|"+e.GetAttribute("ContentType")));
                    }else{
                        string path=e.GetAttribute("PartName");
                        Ensure(e.LocalName=="Override"&&expected.Remove(path)&&
                            e.GetAttribute("ContentType")==Content+parts[path.Substring(1)]);
                    }
                    continue;
                }
                Ensure(!e.HasAttribute("action")&&!e.HasAttribute("href")&&!e.HasAttribute("src")&&
                    !e.HasAttribute("base","http://www.w3.org/XML/1998/namespace"));
                switch(e.LocalName){
                    case "f":
                        Ensure(entry.FullName=="ppt/charts/chart1.xml"&&
                            Regex.IsMatch(e.InnerText,@"\ACoverage!\$([AB])\$2:\$\1\$[2-8]\z"));formulas++;break;
                    case "autoUpdate":Ensure(e.GetAttribute("val")=="0");break;
                    case "sldId":Ensure(entry.FullName=="ppt/presentation.xml");n++;break;
                    case "oleObj":case "oleObject":case "extLst":case "control":case "controls":
                    case "hlinkClick":case "hlinkHover":case "hlinkMouseOver":case "hyperlink":
                    case "externalLink":case "externalReferences":case "definedName":case "formula":
                    case "videoFile":case "audioFile":case "webVideoPr":case "timing":case "transition":
                    case "Relationship":throw new InvalidDataException();
                }
            }
            if(types)Ensure(expected.Count==0&&defaults.Count==0);
            if(links!=null)Ensure(n==links.Length);
            if(entry.FullName=="ppt/presentation.xml")Ensure(n==count);
            if(entry.FullName=="ppt/charts/chart1.xml")Ensure(formulas==2);
        }
        static int DeckPackage(Stream stream,bool book){
            // Every entry name, relationship and content type is fixed by the
            // renderer. The one embedded sheet contains the chart data only.
            Ensure(stream.Length>0&&stream.Length<=(book?512*1024:8*1024*1024));
            stream.Position=0;
            using(var zip=new ZipArchive(stream,ZipArchiveMode.Read,true)){
                int count=book?0:zip.Entries.Count(e=>e.FullName.StartsWith("ppt/slides/slide",StringComparison.Ordinal));
                Ensure(book||count>=1&&count<=20);
                var parts=new Dictionary<string,string>(StringComparer.Ordinal){{"[Content_Types].xml",""},{"_rels/.rels",""}};
                if(book){
                    parts.Add("xl/workbook.xml","spreadsheetml.sheet.main+xml");
                    parts.Add("xl/_rels/workbook.xml.rels","");
                    parts.Add("xl/worksheets/sheet1.xml","spreadsheetml.worksheet+xml");
                    parts.Add("xl/styles.xml","spreadsheetml.styles+xml");
                }else{
                    parts.Add("ppt/presentation.xml","presentationml.presentation.main+xml");
                    parts.Add("ppt/_rels/presentation.xml.rels","");
                    parts.Add("ppt/slideMasters/slideMaster1.xml","presentationml.slideMaster+xml");
                    parts.Add("ppt/slideMasters/_rels/slideMaster1.xml.rels","");
                    parts.Add("ppt/slideLayouts/slideLayout1.xml","presentationml.slideLayout+xml");
                    parts.Add("ppt/slideLayouts/_rels/slideLayout1.xml.rels","");
                    parts.Add("ppt/theme/theme1.xml","theme+xml");
                    parts.Add("ppt/charts/chart1.xml","drawingml.chart+xml");
                    parts.Add("ppt/charts/_rels/chart1.xml.rels","");
                    parts.Add(Embedded,"spreadsheetml.sheet");
                    for(int i=1;i<=count;i++){
                        parts.Add("ppt/slides/slide"+i+".xml","presentationml.slide+xml");
                        parts.Add("ppt/slides/_rels/slide"+i+".xml.rels","");
                    }
                }
                Ensure(zip.Entries.Count==parts.Count);
                var seen=new HashSet<string>(StringComparer.Ordinal);
                foreach(var part in zip.Entries){
                    Ensure(parts.ContainsKey(part.FullName)&&seen.Add(part.FullName)&&part.Length>0&&
                        part.Length==part.CompressedLength&&part.Length<=2*1024*1024);
                    if(part.FullName!=Embedded){DeckXml(part,book,count,parts);continue;}
                    Ensure(!book&&part.Length<=512*1024);
                    using(var data=new MemoryStream()){
                        using(var inner=part.Open())inner.CopyTo(data);
                        Ensure(data.Length==part.Length);DeckPackage(data,true);
                    }
                }
                return count;
            }
        }

        sealed class PresentationJob {
            readonly List<object> refs=new List<object>();
            Process owner;
            dynamic app,docs,doc,slides,windows,shows,protectedViews;
            volatile int pid;
            volatile bool takeover;
            bool adopted;
            readonly string source,sha;
            public PresentationJob(string path,string digest){source=path;sha=digest;}
            dynamic Own(object value){
                Ensure(value!=null&&Marshal.IsComObject(value));
                if(!refs.Any(x=>Object.ReferenceEquals(x,value)))refs.Add(value);
                return value;
            }
            public void Watch(){
                int id=pid;
                if(id!=0&&Exposed(id)&&pid==id){takeover=true;Stop(10);}
            }
            void Hidden(){
                if(owner==null||owner.HasExited||takeover||Exposed(owner.Id)||(int)app.Visible!=0||
                    (int)windows.Count!=0||(int)shows.Count!=0||(int)protectedViews.Count!=0){
                    takeover=true;
                    throw new Failure(10);
                }
            }
            void Exact(){
                Hidden();
                if((int)docs.Count!=1||Object.ReferenceEquals(doc,null)||
                    !Object.ReferenceEquals((object)docs[1],(object)doc)||
                    !String.Equals((string)doc.FullName,source,StringComparison.OrdinalIgnoreCase)||
                    (int)doc.ReadOnly!=-1){takeover=true;throw new Failure(14);}
            }
            static void Continue(){
                if(stopped!=0)throw new Failure(stopped);
            }
            void Activate(){
                Ready(Power);
                var path=Installed(Power);
                if(path==null)throw new Failure(13);
                DateTime start;
                using(var file=File.Open(path,FileMode.Open,FileAccess.Read,FileShare.Read)){
                    if(!Publisher(file,Power))throw new Failure(13);
                    Continue();
                    start=DateTime.UtcNow;
                    app=Own(Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid(Classes[Power]),true)));
                }
                var match=Process.GetProcessesByName(Names[Power]);
                if(match.Length!=1){foreach(var p in match)p.Dispose();throw new Failure(12);}
                owner=match[0];
                if(owner.StartTime.ToUniversalTime()<start||
                    !String.Equals(owner.MainModule.FileName,path,StringComparison.OrdinalIgnoreCase))throw new Failure(12);
                pid=owner.Id;
                docs=Own(app.Presentations);windows=Own(app.Windows);
                shows=Own(app.SlideShowWindows);protectedViews=Own(app.ProtectedViewWindows);
                Hidden();
                if((int)docs.Count!=0)throw new Failure(12);
                adopted=true;
            }
            void Release(){
                try{
                    if(adopted&&!takeover&&!owner.HasExited){
                        Hidden();
                        if(!Object.ReferenceEquals(doc,null)){Exact();doc.Close();}
                        Hidden();
                        if((int)docs.Count!=0)throw new Failure(10);
                        app.Quit();
                    }
                }finally{
                    for(int i=refs.Count-1;i>=0;i--)try{Marshal.FinalReleaseComObject(refs[i]);}catch{}
                    pid=0;
                    if(owner!=null)using(owner){
                        if(adopted&&!takeover&&!owner.WaitForExit(2500))throw new Failure(14);
                    }
                }
            }
            public void Execute(){
                using(var file=File.Open(source,FileMode.Open,FileAccess.Read,FileShare.Read)){
                    Ensure(file.Length>0&&file.Length<=8*1024*1024&&Digest(file)==sha);
                    int count=DeckPackage(file,false);
                    Continue();
                    try{
                        Activate();
                        Continue();Hidden();
                        app.AutomationSecurity=3;
                        Ensure((int)app.AutomationSecurity==3);
                        // Read-only, keep original identity, hidden, no repair.
                        doc=Own(docs.Open2007(source,-1,0,0,0));
                        Exact();
                        slides=Own(doc.Slides);
                        Ensure((int)slides.Count==count);
                        Console.WriteLine("powerpoint|open|"+count+"|"+sha);
                        for(int i=1;i<=count;i++){
                            Continue();Exact();
                            dynamic slide=Own(slides[i]);
                            Ensure((int)slide.SlideIndex==i&&(int)slides.Count==count);
                            string stage=Path.GetFullPath(Guid.NewGuid().ToString("N")+".png");
                            string name=Path.GetFullPath("Slide-"+i.ToString("D2",System.Globalization.CultureInfo.InvariantCulture)+".png");
                            Ensure(stage.Length<=230&&!File.Exists(stage)&&!File.Exists(name));
                            slide.Export(stage,"PNG",1600,900);
                            Continue();Exact();
                            Ensure(Local(stage));
                            File.Move(stage,name);
                            using(var image=File.OpenRead(name)){
                                Ensure(image.Length>0&&image.Length<=8*1024*1024);
                                Console.WriteLine("powerpoint|slide|"+i+"|"+Digest(image));
                            }
                        }
                        Exact();Continue();
                    }finally{Release();}
                    Continue();
                    Ensure(Digest(file)==sha);
                    Console.WriteLine("powerpoint|closed|"+count+"|"+sha);
                }
            }
        }
        public static int PowerPoint(){
            try{
                string run=Console.ReadLine(),digest=Console.ReadLine();
                Ensure(run!=null&&Regex.IsMatch(run,@"\A[0-9a-f]{32}\z")&&digest!=null&&Regex.IsMatch(digest,@"\A[0-9a-f]{64}\z"));
                var destination=Path.GetFullPath(Environment.CurrentDirectory);
                Ensure(Local(destination)&&destination.Length<=188&&Regex.IsMatch(Path.GetFileName(destination),@"\Aslides-[0-9a-f]{32}\z"));
                var source=Path.Combine(Path.GetDirectoryName(destination),"research-"+run,"Briefing.pptx");
                Ensure(Local(source));
                var job=new PresentationJob(source,digest);
                var timer=Stopwatch.StartNew();
                var cancel=new Thread(delegate(){
                    try{if(Console.ReadLine()=="STOP")Stop(5);}catch{Stop(5);}
                });
                cancel.IsBackground=true;cancel.Start();
                var task=new Thread(delegate(){
                    try{job.Execute();}
                    catch(Failure f){Stop(f.Code);}
                    catch(Exception e){Console.Error.WriteLine("powerpoint|"+e.GetType().Name+"|"+e.HResult.ToString("X8"));Stop(14);}
                });
                task.SetApartmentState(ApartmentState.STA);
                task.IsBackground=true;task.Start();
                while(task.IsAlive){
                    if(GetAsyncKeyState(27)<0)Stop(5);
                    if(timer.ElapsedMilliseconds>75000)Stop(15);
                    job.Watch();
                    if(stopped!=0){task.Join(3000);return stopped;}
                    Thread.Sleep(40);
                }
                return stopped;
            }catch(Failure f){return f.Code;}
            catch{return 6;}
        }
    }
}
