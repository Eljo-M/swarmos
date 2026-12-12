// SPDX-License-Identifier: MIT
// No Office activation or session enumeration. Supply a synthetic Briefing.pptx
// built by research_export::office::deck and the compiled companion only.
using System;
using System.IO;
using System.Reflection;
using System.Text;

static class PowerPointTests {
    static MethodInfo parse;
    static void Check(bool ok){if(!ok)throw new InvalidDataException();}
    static int Parse(byte[] data){
        using(var stream=new MemoryStream(data,false))
            return (int)parse.Invoke(null,new object[]{stream,false});
    }
    // The renderer uses stored entries. Keep asset lengths fixed so the
    // negative cases retain the ZIP directory structure and XML framing.
    static byte[] Replace(byte[] data,string from,string to){
        Check(from.Length==to.Length);
        var latin=Encoding.GetEncoding(28591);
        var text=latin.GetString(data);
        Check(text.Contains(from));
        return latin.GetBytes(text.Replace(from,to));
    }
    static void Deny(byte[] data){
        try{Parse(data);}
        catch(TargetInvocationException e){
            if(e.InnerException is InvalidDataException||e.InnerException is System.Xml.XmlException)return;
            throw;
        }
        throw new InvalidDataException("Unexpected package acceptance");
    }
    public static int Main(string[] args){
        try{
            Check(args.Length==2||args.Length==3&&args[2]=="--publisher");
            string companion=Path.GetFullPath(args[0]),deck=Path.GetFullPath(args[1]);
            Check(!companion.StartsWith(@"\\",StringComparison.Ordinal)&&Path.GetFileName(companion)=="SwarmActions.exe");
            Check(!deck.StartsWith(@"\\",StringComparison.Ordinal)&&Path.GetExtension(deck)==".pptx");
            Check(new FileInfo(deck).Length<=8*1024*1024);
            const BindingFlags flags=BindingFlags.Static|BindingFlags.NonPublic;
            var host=Assembly.Load(File.ReadAllBytes(companion)).GetType("Host+Office",true);
            parse=host.GetMethod("DeckPackage",flags);
            byte[] original=File.ReadAllBytes(deck);
            int count=Parse(original);
            Check(count>=3&&count<=20);
            Deny(Replace(original,"presentation.main+xml","macroEnabled.main+xml"));
            Deny(Replace(original,"Coverage!$A$2","Coverage!$Z$2"));
            Deny(Replace(original,"../embeddings/Coverage.xlsx","../embeddings/External.xlsx"));
            Deny(Replace(original,"../theme/theme1.xml","http://example.test"));
            Deny(Replace(original,"slideMasters/slideMaster1.xml","slideMasters/slideMaster9.xml"));
            Deny(Replace(original,"xl/worksheets/sheet1.xml","xl/worksheets/sheet9.xml"));
            Deny(Replace(original,"autoUpdate val=\"0\"","autoUpdate val=\"1\""));
            Deny(Replace(Replace(original,"<v>","<f>"),"</v>","</f>"));
            Deny(new byte[55]);
            Console.WriteLine("PASS renderer preflight "+count+" slides, 9 malformed package refusals.");
            if(args.Length==3){
                Check(host.GetMethod("Installed",flags).Invoke(null,new object[]{2})!=null);
                Console.WriteLine("PASS installed Microsoft PowerPoint publisher and machine registration.");
            }
            return 0;
        }catch(Exception ex){Console.Error.WriteLine(ex.GetBaseException().GetType().Name);return 1;}
    }
}
