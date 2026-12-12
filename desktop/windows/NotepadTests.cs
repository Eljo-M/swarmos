// SPDX-License-Identifier: MIT
// Compile for .NET Framework x64. Pass the companion path only. No app is launched.
using System;
using System.IO;
using System.Reflection;
using System.Text;
static class NotepadTests {
    static Type app;
    static object Call(string method,params object[] args){
        return app.GetMethod(method,BindingFlags.Static|BindingFlags.NonPublic).Invoke(null,args);
    }
    static void Refuse(string method,string data){
        try{Call(method,data);}catch(TargetInvocationException){return;}
        throw new InvalidDataException("Unexpected acceptance by "+method);
    }
    static void Require(bool b){if(!b)throw new InvalidDataException("Unexpected guard result");}
    static string B64(string text){return Convert.ToBase64String(Encoding.UTF8.GetBytes(text));}
    static void Main(string[] args){
        app=Assembly.Load(File.ReadAllBytes(args[0])).GetType("Host+Notepad",true);
        const string id="00112233445566778899aabbccddeeff";
        var name=(string)Call("FileName","windows-"+id);
        Require(name=="Swarm-"+id+".txt");
        foreach(var folder in new[]{"windows-"+id+"0","windows-"+id+"\n","windows-../","windows-"+id.ToUpperInvariant(),"other-"+id})
            Refuse("FileName",folder);
        Require((bool)Call("MatchTitle",name+" - Notepad",name,false));
        Require((bool)Call("MatchTitle","*Swarm-"+id+" - Notepad",name,true));
        foreach(var title in new[]{"*"+name+" - Notepad","private - Notepad",name+".exe - Notepad",name+" - Notepad editor"})
            Require(!(bool)Call("MatchTitle",title,name,false));
        foreach(var input in new[]{"","   ","a\r\nb","a\0b","a\u202eb",new string('a',16001)})Refuse("Payload",B64(input));
        Refuse("Payload",B64("test")+" ");Refuse("Payload","/w==");
        const string text="item\t123\n東京 • ✓\n";
        Require((string)Call("Payload",B64(text))==text);
        Require((string)Call("Normal",text.Replace("\n","\r\n"))==text);
        Require((bool)Call("Supported","RichEditD2DPT")&&!(bool)Call("Supported","Terminal"));
        Console.WriteLine("PASS editor filename, title, native class, UTF-8, newlines and payload guards.");
    }
}
