// SPDX-License-Identifier: MIT
// Headless production policy tests. Loading the assembly never calls Main.
using System;
using System.Drawing;
using System.IO;
using System.Reflection;
using System.Text;

static class GridTests {
    static Type access;
    static int checks;
    static object Call(string name,params object[] args){
        return access.GetMethod(name,BindingFlags.Static|BindingFlags.NonPublic).Invoke(null,args);
    }
    static void Expect(bool ok){
        if(!ok)throw new InvalidOperationException("Check "+checks);
        checks++;
    }
    static void Refused(string method,params object[] args) {
        try{Call(method,args);}
        catch(TargetInvocationException error){
            Expect(error.InnerException.GetType().Name=="Refusal");return;
        }
        throw new InvalidOperationException("Expected refusal in "+method);
    }
    static void Main(string[] args){
        if(args.Length!=1)throw new ArgumentException("Specify the built companion.");
        var host=Assembly.LoadFrom(Path.GetFullPath(args[0])).GetType("Host",true);
        access=host.GetNestedType("Access",BindingFlags.NonPublic);
        foreach(var raw in new[]{"0","-0"," 1","12 ","01","+1","13","-1","1\n","1.00","1e3","4294967296"})
            Refused("GridIndex",raw,12);
        Expect((int)Call("GridIndex","12",12)==12);
        foreach(var raw in new[]{"1,200","1.2","1.234","-0","-0.00","+1","1e2","=A1","001","-01.11",
            "—","$1","€1","Ⅳ","1."," 1","1 ","0,12","10\r\n","1000000000","-1000000000.00","10\u200b","2\0","−1"})
            Refused("MinorUnits",raw);
        Expect((long)Call("MinorUnits","0.00")==0);
        Expect((long)Call("MinorUnits","42")==4200);
        Expect((long)Call("MinorUnits","-0.01")==-1);
        Expect((long)Call("MinorUnits","-999999999.99")==-99999999999L);
        Expect((long)Call("MinorUnits","999999999.99")==99999999999L);
        foreach(var forbidden in new[]{"","A  B"," Total","Total\n","Passwords","MFA","Payroll","OTP","Account","Token",
            "Bank records","Open file.exe","<grid>","Tоtal","A\u202eB","Ｆigures","Total2","A\tB",new String('A',49)})
            Expect(!(bool)Call("GridLabel",forbidden));
        Expect((bool)Call("GridLabel","Sales totals"));
        var area=new Rectangle(-1024,5,600,420);
        var a=new Rectangle(-998,15,125,25);
        var b=new Rectangle(-998,40,125,25);
        Expect((bool)Call("GridCells",area,new[]{a,b}));
        foreach(var bad in new[]{a,new Rectangle(-999,40,125,25),new Rectangle(-998,36,125,25),
            new Rectangle(-998,40,124,25),new Rectangle(-998,40,125,1),new Rectangle(-998,423,125,25)})
            Expect(!(bool)Call("GridCells",area,new[]{a,bad}));
        Expect(!(bool)Call("GridCells",area,new Rectangle[0]));
        Expect(!(bool)Call("GridCells",area,new Rectangle[13]));
        byte[] key=Encoding.ASCII.GetBytes(new String('a',64));
        string first=(string)Call("GridMac",key,1,100L);
        Expect(first.Length==64&&first==(string)Call("GridMac",key,1,100L));
        Expect(first!=(string)Call("GridMac",key,2,100L));
        Expect(first!=(string)Call("GridMac",key,1,-100L));
        key[0]++;
        Expect(first!=(string)Call("GridMac",key,1,100L));
        Console.WriteLine("Passed {0} standalone grid checks. No UI Automation providers used.",checks);
    }
}
