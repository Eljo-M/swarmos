// SPDX-License-Identifier: MIT
// Framework csc /target:exe /platform:x64 /codepage:65001 /r:System.Drawing.dll /out:work\devbuild\OfficeTests.exe desktop\windows\OfficeTests.cs
// Run at the repository root. No app starts unless --excel, --word or --both
// is explicitly passed. --live additionally leaves approved files open.
using System;
using System.IO;
using System.Diagnostics;
using System.Drawing;
using System.Linq;
using System.Reflection;
using System.Text;
using System.Text.RegularExpressions;
using System.Security.Cryptography;

static class OfficeTests {
    const string Table="column\tblank\tnumeric\tsum\n1\t0\t4\t15.75\n2\t1\t3\t-0.25\n3\t0\t0\t\n4\t0\t4\t177.125\n";
    const string Brief="Quarterly operations review\n\nThe first group totals 15.75, and the second totals -0.25.\nThe last group totals 177.125.\n\nReview exceptions with the team · café Ω 東京";
    static readonly UTF8Encoding Utf8=new UTF8Encoding(false,true);
    static readonly string[] Files={"Table.xlsx","Brief.docx"};
    static string exe,root;
    static string B64(string text){return Convert.ToBase64String(Utf8.GetBytes(text));}
    static string Digest(byte[] bytes){
        using(var sha=SHA256.Create())return BitConverter.ToString(sha.ComputeHash(bytes)).Replace("-","").ToLowerInvariant();
    }
    static void Assert(bool ok,string check){if(!ok)throw new InvalidDataException(check);}
    static void Headless(){
        var office=Assembly.Load(File.ReadAllBytes(exe)).GetType("Host+Office",true);
        const BindingFlags flags=BindingFlags.NonPublic|BindingFlags.Static;
        var matrix=office.GetMethod("Table",flags);
        var compare=office.GetMethod("SameTable",flags);
        var data=(object[,])matrix.Invoke(null,new object[]{Table});
        Assert(data.GetLength(0)==5&&(double)data[2,3]==-.25&&data[3,3]==null,"Expected typed numbers");
        var copy=(object[,])Array.CreateInstance(typeof(object),new[]{5,4},new[]{1,1});
        for(int r=0;r<5;r++)for(int c=0;c<4;c++)copy[r+1,c+1]=data[r,c];
        Assert((bool)compare.Invoke(null,new object[]{copy,data}),"1-based matrix");
        copy[3,4]="-0.25";
        Assert(!(bool)compare.Invoke(null,new object[]{copy,data}),"String coercion");
        foreach(var invalid in new[]{"=1+1","1e10","1.1234567","12345678901234567891","@SUM(1)","-1+2","1,23"}){
            try{matrix.Invoke(null,new object[]{Table.Replace("15.75",invalid)});}
            catch(TargetInvocationException){continue;}
            throw new InvalidDataException("Rejected cell was accepted");
        }
        var decode=office.GetMethod("Decode",flags);
        Assert((string)decode.Invoke(null,new object[]{B64(Brief)})==Brief,"Brief decoding");
        foreach(var invalid in new[]{"",B64("\0"),B64("hidden\u202etext"),B64("x\r\ny"),B64(new string('x',16001)),"//8="}){
            try{decode.Invoke(null,new object[]{invalid});}
            catch(TargetInvocationException){continue;}
            throw new InvalidDataException("Rejected brief was accepted");
        }
        Console.WriteLine("PASS typed numeric matrix, exact readback, 13 malformed-input refusals.");
        var candidate=office.GetMethod("Candidate",flags);
        var tile=new Rectangle(-1560,10,1300,900);
        var args=new object[]{tile,-1500,210,60,24,Point.Empty};
        Assert((bool)candidate.Invoke(null,args)&&(Point)args[5]==new Point(-1470,222),"Non-primary range");
        foreach(int[] bad in new[]{new[]{-1500,210,0,30},new[]{-120,300,1,5},new[]{0,0,90,80},
            new[]{Int32.MaxValue,210,30,30},new[]{-1500,210,30,65536}}){
            Assert(!(bool)candidate.Invoke(null,new object[]{tile,bad[0],bad[1],bad[2],bad[3],Point.Empty}),"Invalid rectangle");
        }
        var contains=office.GetMethod("InFragment",flags);
        Assert((bool)contains.Invoke(null,new object[]{5,15,7,7}),"Word collapsed text position");
        Assert(!(bool)contains.Invoke(null,new object[]{5,15,15,15}),"Word next fragment");
        Assert(!(bool)contains.Invoke(null,new object[]{5,15,7,19}),"Unrelated span");
        var fragment=office.GetMethod("FragmentEnd",flags);
        Assert((int)fragment.Invoke(null,new object[]{"Title\rBody",0})==5,"No line crossing");
        Assert((int)fragment.Invoke(null,new object[]{new string('x',13)+"\ud83d\udc1d.",0})==15,"No split surrogate");
        Console.WriteLine("PASS native range boundaries, Word hit identity limits and Unicode probes.");
    }
    static string Invoke(string mode,string input="",string pin=null){
        using(var proc=new Process()){
            proc.StartInfo=new ProcessStartInfo(exe,mode){WorkingDirectory=root,UseShellExecute=false,CreateNoWindow=true,
                RedirectStandardOutput=true,RedirectStandardInput=true,RedirectStandardError=true};
            if(pin!=null)proc.StartInfo.EnvironmentVariables["SWARM_APPROVED_DISPLAY"]=pin;
            bool diagnostic=mode=="office-live --display";
            if(diagnostic)proc.StartInfo.EnvironmentVariables["SWARM_OFFICE_DIAGNOSTICS"]="1";
            proc.Start();
            var stdout=proc.StandardOutput.ReadToEndAsync();
            var stderr=proc.StandardError.ReadToEndAsync();
            proc.StandardInput.Write(input);proc.StandardInput.Close();
            if(!proc.WaitForExit(85000)){
                throw new TimeoutException("Companion timeout. Test applications left untouched.");
            }
            if(diagnostic){
                var summary=stderr.Result.Split(new[]{'\r','\n'},StringSplitOptions.RemoveEmptyEntries)
                    .Where(line=>Regex.IsMatch(line,@"\Aprobe\|[01]\|(Ready|Pane|Window|Fragment|Covered|Outside|WrongOwner|NoRange|WrongRange|ComUnavailable|Unsupported|NotVisible|Unstable|Confirmed|Skipped|Waiting|Resumed|Obstructed|Disabled)\z"))
                    .GroupBy(line=>line).Select(g=>g.Key+"|"+g.Count()).ToArray();
                foreach(string row in summary)Console.WriteLine(row);
                File.WriteAllLines(Path.Combine(root,"probes.log"),summary,Utf8);
            }
            if(proc.ExitCode!=0)throw new InvalidDataException("Exit "+proc.ExitCode+" during Office operation.");
            return stdout.Result.Trim();
        }
    }
    static void Run(string apps,bool live){
        var test=new[]{apps!="--word",apps!="--excel"};
        var bodies=new[]{Table,Brief};
        var payload=new StringBuilder();
        var status=Invoke("office-status");
        Console.WriteLine("Before "+status);
        for(int i=0;i<2;i++){
            if(test[i])Assert(status.Contains((i==0?"\"excel\"":"\"word\"")+":\"ready\""),"Application is busy or untrusted");
            payload.AppendLine(test[i]?B64(bodies[i]):"-");
        }
        string selected=Regex.Match(Invoke("displays"),@"\{""id"":""(?<id>[\\.A-Z0-9]+)"",[^{}]+""primary"":true,[^{}]+\}").Value;
        Assert(selected.Length>0,"Primary display unavailable");
        payload.AppendLine(selected.Split('"')[3].Replace(@"\\",@"\"));
        var clock=Stopwatch.StartNew();
        string events=Invoke(live?"office-live --display":"office --display",payload.ToString(),selected);
        var state=new int[2];var observations=new int[2];var waited=new bool[2];
        foreach(string line in events.Split(new[]{'\r','\n'},StringSplitOptions.RemoveEmptyEntries)){
            var parts=line.Split('|');
            Assert(parts.Length>=4&&parts[0]=="office","Event format");
            int i=int.Parse(parts[1]);
            Assert(i>=0&&i<2&&test[i],"Unexpected app event");
            if(parts[2]=="uncover"){
                Assert(live&&parts.Length==4&&state[i]==1&&!waited[i]&&
                    (parts[3]=="covered"||parts[3]=="disabled"),"Invalid visibility wait");
                waited[i]=true;continue;
            }
            if(parts[2]=="show"){
                Assert(live&&parts.Length==5&&state[i]==1,"Unexpected range observation");
                int.Parse(parts[3]);int.Parse(parts[4]);observations[i]++;
                continue;
            }
            Assert(parts.Length==4,"Digest event format");
            string op=new[]{"open","populate","save"}[state[i]++];
            byte[] bytes=op=="save"?File.ReadAllBytes(Path.Combine(root,Files[i])):Utf8.GetBytes(op=="open"?"":bodies[i]);
            Assert(parts[2]==op&&parts[3]==Digest(bytes),"Incorrect "+op+" digest");
        }
        for(int i=0;i<2;i++)Assert(state[i]==(test[i]?3:0),"Incomplete operation");
        File.WriteAllText(Path.Combine(root,"witness.log"),events,Utf8);
        Console.WriteLine("Verified events and files in "+clock.ElapsedMilliseconds+" ms. Native ranges Excel "+observations[0]+", Word "+observations[1]);
        if(live)for(int i=0;i<2;i++)if(test[i])Assert(observations[i]>0,"Files passed but a live range was not verified. See probes.log.");
    }
    public static int Main(string[] args){
        try{
            Assert(args.Length>=1&&args.Length<=3,"Expected companion path [--excel|--word|--both [--live]]");
            exe=Path.GetFullPath(args[0]);
            Assert(!exe.StartsWith(@"\\")&&Path.GetFileName(exe)=="SwarmActions.exe","Expected trusted companion");
            Headless();
            if(args.Length==1)return 0;
            Assert(new[]{"--excel","--word","--both"}.Contains(args[1])&&(args.Length<3||args[2]=="--live"),"Invalid test mode");
            root=Path.GetFullPath("work/ot-"+Guid.NewGuid().ToString("N"));
            Assert(!Directory.Exists(root),"Unexpected directory collision");
            Directory.CreateDirectory(root);
            Console.WriteLine("Evidence "+Path.GetFileName(root));
            try{Run(args[1],args.Length==3);}
            finally{
                string status=Invoke("office-status");
                if(args.Length==2){
                    var grace=Stopwatch.StartNew();
                    while(grace.ElapsedMilliseconds<5000&&status.Contains("running")){
                        System.Threading.Thread.Sleep(150);
                        status=Invoke("office-status");
                    }
                    if(args[1]!="--word")Assert(status.Contains("\"excel\":\"ready\""),"Excel did not exit");
                    if(args[1]!="--excel")Assert(status.Contains("\"word\":\"ready\""),"Word did not exit");
                }
                Console.WriteLine("After "+status);
            }
            return 0;
        }catch(Exception ex){Console.Error.WriteLine(ex.Message);return 1;}
    }
}
