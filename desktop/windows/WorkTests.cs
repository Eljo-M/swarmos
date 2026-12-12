// SPDX-License-Identifier: MIT
// Compile as a standalone test executable in work/devbuild with Framework csc.
// Run from the repository root. The default test never creates a window.
// WorkTests.exe work/devbuild/SwarmActions.exe [--visible [--preview]]
// --visible opens two disposable workspaces; leave them uncovered and untouched.
// --preview asks only the owned work window to paint its client into a bitmap.
using System;
using System.IO;
using System.Linq;
using System.Diagnostics;
using System.Reflection;
using System.Text;
using System.Text.RegularExpressions;
using System.Security.Cryptography;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;

static class WorkTests {
    [StructLayout(LayoutKind.Sequential)] struct Rect { public int left,top,right,bottom; }
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h,out int pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h,out Rect r);
    [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr h,IntPtr dc,uint flags);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h,StringBuilder title,int n);
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr ctx);
    delegate bool Visit(IntPtr h,IntPtr arg);
    [DllImport("user32.dll")] static extern bool EnumThreadWindows(uint thread,Visit callback,IntPtr arg);
    static bool preview;
    static void Capture(Process proc,string dir){
        var old=SetThreadDpiAwarenessContext(new IntPtr(-4));
        try{
            IntPtr form=IntPtr.Zero;
            proc.Refresh();
            foreach(ProcessThread thread in proc.Threads){
                EnumThreadWindows((uint)thread.Id,delegate(IntPtr h,IntPtr state){
                    int pid;
                    if(GetWindowThreadProcessId(h,out pid)==0||pid!=proc.Id||!IsWindowVisible(h))return true;
                    var title=new StringBuilder(128);
                    if(GetWindowText(h,title,title.Capacity)>0&&title.ToString()=="SwarmOS   /   Work review")form=h;
                    return true;
                },IntPtr.Zero);
            }
            Rect rect;
            if(form==IntPtr.Zero||!GetClientRect(form,out rect)||rect.right<=0||rect.bottom<=0||
                rect.right>4096||rect.bottom>3000)return;
            using(var image=new Bitmap(rect.right,rect.bottom,PixelFormat.Format24bppRgb)){
                using(var surface=Graphics.FromImage(image)){
                    var dc=surface.GetHdc();
                    int pid;
                    try{
                        if(proc.HasExited||GetWindowThreadProcessId(form,out pid)==0||pid!=proc.Id||
                           !PrintWindow(form,dc,1))return; // PW_CLIENTONLY; never capture the screen
                    }finally{surface.ReleaseHdc(dc);}
                }
                image.Save(Path.Combine(dir,"preview.png"),ImageFormat.Png);
            }
        }finally{if(old!=IntPtr.Zero)SetThreadDpiAwarenessContext(old);}
    }
    static readonly UTF8Encoding Utf8=new UTF8Encoding(false,true);
    static readonly string[] Roles={"Analyst","Auditor","Developer","Organizer","Writer","Designer","Researcher"};
    static readonly string[] Tools={"table","inspect","edit","checklist","mail","page","report"};
    static readonly string[] Texts={
        "column\tblank\tnumeric\tsum\n1\t0\t2\t15.75\n2\t1\t1\t-0.25\n3\t0\t0\t\n",
        "sample.rs\n\nBytes · 55\nLines · 3\nWords · 10\nBlank lines · 0\nLines with trailing spaces · 1\nLine endings · LF\nSHA-256 · "+new string('a',64),
        "Updated copy of sample.rs · line 2\n\n@@ -1,3 +1,3 @@\n first\n-old\n+new\n third\n",
        "# Check release\n\n- [ ] Compare sizes\n- [x] Read the preview\n\n## Later\n\n- [ ] Archive the draft\n",
        "Subject: Project handoff\n\nPlease review the edited text and table. All drafts stay local. Résumé · Ω · 東京.\n\nThanks.",
        "Status\n\nLocal text only.\n\n<script>doNotExecute()</script>\n\nNext steps\n\nReview the copy.",
        "# Test report\n\n## Scope\n\nA synthetic document with Unicode. Data stays local.\n\n## Next\n\n- Review the result\n"
    };
    static void Assert(bool ok,string reason){if(!ok)throw new InvalidDataException(reason);}
    static string Hash(byte[] data){
        using(var h=SHA256.Create())return BitConverter.ToString(h.ComputeHash(data)).Replace("-","").ToLowerInvariant();
    }
    static int Rows(Type input,string role,string tool,string text){
        var data=Activator.CreateInstance(input,new object[]{role,tool,text});
        return ((System.Collections.ICollection)input.GetField("Rows").GetValue(data)).Count;
    }
    static void Reject(Type input,string role,string tool,string text){
        try{Rows(input,role,tool,text);}
        catch(TargetInvocationException e){if(e.InnerException is InvalidDataException)return;throw;}
        throw new InvalidDataException("Accepted invalid input for "+tool);
    }
    static void Refuse(Action operation,string name){
        try{operation();}
        catch(TargetInvocationException e){if(e.InnerException is InvalidDataException)return;throw;}
        throw new InvalidDataException("Unexpected review decision: "+name);
    }
    // Invoke the exact state machine used by the dialog without displaying it.
    // The read delegate stands for a final, independently checked UI readback.
    static void Review(Type input){
        var type=input.Assembly.GetType("Host+WorkReview",true);
        var products=Array.CreateInstance(input,3);
        int[] kinds={4,0,3};
        for(int i=0;i<kinds.Length;i++){
            int t=kinds[i];
            products.SetValue(Activator.CreateInstance(input,new object[]{Roles[t],Tools[t],Texts[t]}),i);
        }
        object review=Activator.CreateInstance(type,new object[]{products});
        Func<string,bool> flag=name=>(bool)type.GetProperty(name).GetValue(review,null);
        Func<bool,bool> close=button=>(bool)type.GetMethod("Close").Invoke(review,new object[]{button});
        Func<long,bool> expired=ms=>(bool)type.GetMethod("Expired").Invoke(review,new object[]{ms});
        Action<int,string> change=(slot,value)=>type.GetMethod("Change").Invoke(review,new object[]{slot,value});
        Func<Func<int,string>,string[]> keep=read=>(string[])type.GetMethod("Keep").Invoke(review,new object[]{read});
        Assert(!expired(7999)&&expired(8000)&&!flag("CanKeep"),"Untouched countdown");
        Refuse(()=>keep(i=>Texts[kinds[i]]),"No edits");
        Refuse(()=>change(1,"edited"),"Read-only slot");
        string draft=Texts[4]+"\nReviewed Ω / 東京";
        string checks=Texts[3].Replace("[ ] Compare","[x] Compare");
        change(0,draft);
        Assert(!expired(3600000)&&flag("Held")&&flag("CanKeep"),"Edited draft must wait indefinitely");
        Assert(!close(false)&&!close(false)&&flag("DiscardPending"),"Repeated title-bar close");
        change(2,checks);
        Assert(!flag("DiscardPending")&&!close(true)&&close(true),"Change invalidates discard consent");
        Refuse(()=>keep(i=>i==0?draft:Texts[3]),"Stale checklist readback");
        foreach(var invalid in new[]{"",new string('x',16001),"hidden\u202etext","\ud800"}){
            change(0,invalid);
            Assert(!flag("CanKeep")&&!expired(3600000),"Invalid pending draft");
            Refuse(()=>keep(i=>i==0?invalid:checks),"Invalid draft must not export any slot");
        }
        change(0,draft);
        var rows=keep(i=>i==0?draft:checks);
        Assert(rows.SequenceEqual(new[]{"review64|0|"+Convert.ToBase64String(Utf8.GetBytes(draft)),
            "review64|2|"+Convert.ToBase64String(Utf8.GetBytes(checks))}),"Exact reviewed bytes and slot order");
        change(0,Texts[4]);
        Assert(keep(i=>checks).Length==1,"Reverted draft must not export");
        change(2,Texts[3]);
        Assert(!flag("Changed")&&!flag("CanKeep")&&close(false),"Clean review");
        Console.WriteLine("Validated unsaved draft and checklist decisions, readback and explicit discard.");
    }
    static void Headless(string exe){
        var input=Assembly.Load(File.ReadAllBytes(exe)).GetType("Host+WorkInput",true);
        int[] expected={3,8,0,8,0,0,0};
        for(int i=0;i<Tools.Length;i++)
            Assert(Rows(input,Roles[i],Tools[i],Texts[i])==expected[i],"Unexpected row count for "+Tools[i]);
        Assert(Rows(input,"Writer","checklist","A freeform checklist")==0,"Fallback view");
        Assert(Rows(input,"Analyst","table",Texts[0].TrimEnd('\n'))==3,"TSV without final newline");
        Reject(input,"1","report","x");
        Reject(input,"Operator","execute","test");
        Reject(input,"Writer","mail","header\r\nline");
        Reject(input,"Writer","mail","\0");
        Reject(input,"Writer","mail","hidden\u202etext");
        Reject(input,"Writer","mail",new string('x',16001));
        Reject(input,"Analyst","table",Texts[0].Replace("15.75","=1+2"));
        Reject(input,"Analyst","table",Texts[0].Replace("1\t0\t2","1\t9999\t2"));
        Reject(input,"Analyst","table",Texts[0].Replace("2\t1\t1","3\t1\t1"));
        Reject(input,"Auditor","inspect","single line");
        Console.WriteLine("Validated all seven tools, two boundary cases and ten refusals.");
        Review(input);
    }
    static string Invoke(string exe,string dir,string args,string pin,string payload){
        using(var process=new Process()){
            process.StartInfo=new ProcessStartInfo(exe,args){WorkingDirectory=dir,UseShellExecute=false,
                CreateNoWindow=true,RedirectStandardInput=true,RedirectStandardOutput=true,RedirectStandardError=true};
            if(pin!=null)process.StartInfo.EnvironmentVariables["SWARM_APPROVED_DISPLAY"]=pin;
            process.Start();
            try{
                var text=process.StandardOutput.ReadToEndAsync();
                var errors=process.StandardError.ReadToEndAsync();
                process.StandardInput.Write(payload);process.StandardInput.Close();
                if(preview&&args=="work --display"&&!process.WaitForExit(3200))Capture(process,dir);
                Assert(process.WaitForExit(30000),"Timed out. Keep the workspace visible and do not click during this test.");
                Assert(process.ExitCode==0&&errors.Result=="","Companion failed "+process.ExitCode+" "+errors.Result);
                return text.Result;
            }finally{if(!process.HasExited){process.Kill();process.WaitForExit(1000);}}
        }
    }
    static void Visible(string exe,int first,int count){
        string dir=Path.GetFullPath("work/work-review-"+Guid.NewGuid().ToString("N"));
        Assert(!Directory.Exists(dir),"Fixture directory collision.");
        Directory.CreateDirectory(dir);
        var raw=Invoke(exe,dir,"displays",null,"");
        var m=Regex.Match(raw,@"\{""id"":""(?<id>[\\\.A-Z0-9]+)"",""x"":(?<x>-?\d+),""y"":(?<y>-?\d+),""width"":(?<w>\d+),""height"":(?<h>\d+),""primary"":true,""dpi"":\d+\}");
        Assert(m.Success,"Missing primary display.");
        int left=int.Parse(m.Groups["x"].Value),top=int.Parse(m.Groups["y"].Value);
        int right=left+int.Parse(m.Groups["w"].Value),bottom=top+int.Parse(m.Groups["h"].Value);
        var payload=new StringBuilder().AppendLine(count.ToString());
        for(int i=first;i<first+count;i++)
            payload.AppendLine(Roles[i]).AppendLine(Tools[i]).AppendLine(Convert.ToBase64String(Utf8.GetBytes(Texts[i])));
        payload.AppendLine(m.Groups["id"].Value.Replace(@"\\",@"\"));
        var time=Stopwatch.StartNew();
        string events=Invoke(exe,dir,"work --display",m.Value,payload.ToString());
        var state=new int[count];var prefix=new int[count];
        foreach(string line in events.Split(new[]{'\r','\n'},StringSplitOptions.RemoveEmptyEntries)){
            var fields=line.Split('|');
            Assert(fields.Length==5,"Unrequested edit or invalid host event.");
            int slot=int.Parse(fields[0]);int x=int.Parse(fields[2]),y=int.Parse(fields[3]);
            Assert(slot>=0&&slot<count&&x>=left&&x<right&&y>=top&&y<bottom,"Unexpected event target.");
            var body=Texts[first+slot];var digest=fields[4];
            if(fields[1]=="open"){
                Assert(state[slot]==0&&digest==Hash(new byte[0]),"Invalid open.");
                state[slot]=1;
            }else if(fields[1]=="insert"){
                Assert(state[slot]==1,"Unexpected insert.");
                int pos=prefix[slot]+1;
                while(pos<=body.Length&&Hash(Utf8.GetBytes(body.Substring(0,pos)))!=digest)pos++;
                Assert(pos<=body.Length,"Readback is not a longer prefix.");
                prefix[slot]=pos;
            }else{
                Assert(fields[1]=="save"&&state[slot]==1&&prefix[slot]==body.Length,"Unexpected save.");
                var bytes=File.ReadAllBytes(Path.Combine(dir,"Agent-"+(slot+1)+".txt"));
                Assert(bytes.SequenceEqual(Utf8.GetBytes(body))&&Hash(bytes)==digest,"Wrong saved bytes.");
                state[slot]=2;
            }
        }
        Assert(state.All(x=>x==2)&&Directory.GetFileSystemEntries(dir).Length==count+
            (preview&&File.Exists(Path.Combine(dir,"preview.png"))?1:0),"Incomplete or unexpected outputs.");
        Assert(time.ElapsedMilliseconds>=7750,"Review ended prematurely.");
        File.WriteAllText(Path.Combine(dir,"witness.log"),events,Utf8);
        Console.WriteLine("Verified "+count+" lanes in "+time.ElapsedMilliseconds+" ms. Evidence "+dir);
    }
    public static int Main(string[] args){
        Assert(args.Length==1||args.Length==2&&args[1]=="--visible"||
            args.Length==3&&args[1]=="--visible"&&args[2]=="--preview","Specify a locally built companion and optionally --visible [--preview].");
        preview=args.Length==3;
        var exe=Path.GetFullPath(args[0]);
        Assert(!exe.StartsWith(@"\\")&&Path.GetFileName(exe)=="SwarmActions.exe","Use a trusted local companion.");
        Headless(exe);
        if(args.Length>=2){Visible(exe,0,4);Visible(exe,4,3);}
        return 0;
    }
}
