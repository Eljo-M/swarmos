// SPDX-License-Identifier: MIT
// Only pure predicates in the built companion. No live app, UIA, environment
// modification or process/window enumeration is needed for this suite.
using System;
using System.Globalization;
using System.Reflection;
using System.IO;

static class CalculatorTests {
    static Type host,access;
    static int count;
    static object Call(Type type,string method,params object[] inputs){
        return type.GetMethod(method,BindingFlags.Static|BindingFlags.NonPublic).Invoke(null,inputs);
    }
    static void Test(bool condition,string reason){
        count++;
        if(!condition)throw new InvalidOperationException(reason);
    }
    static NumberFormatInfo Format(string group,string decimalMark,params int[] sizes){
        return new NumberFormatInfo{NumberDecimalSeparator=decimalMark,NumberGroupSeparator=group,NumberGroupSizes=sizes};
    }
    static void Parse(NumberFormatInfo format,string raw,string expected){
        Test((string)Call(host,"CalculatorInteger",raw,format)==expected,"Failed display case "+count);
    }
    static void Positive(){
        var us=Format(",",".",3);
        Parse(us,"Display is 0","0");
        Parse(us,"Display is 123456","123456");
        Parse(us,"Display is 999,998,000,001","999998000001");
        Parse(us,"Display is −345,000","-345000");
        Parse(us,"-42","-42");
        Parse(Format(".",",",3),"Die Anzeige lautet 1.234.567","1234567");
        Parse(Format(".",",",3),"Lo schermo è 1.200","1200");
        Parse(Format(".",",",3),"La pantalla muestra 1.200","1200");
        Parse(Format(".",",",3),"A exibição é 123","123");
        Parse(Format("\u00a0",",",3),"L’affichage est 1\u202f234","1234");
        Parse(Format("\u202f",",",3),"L’affichage est 1\u00a0234","1234");
        Parse(Format("’",".",3),"Display is 123’456","123456");
        Parse(Format(" ",",",3),"1 234","1234");
        Parse(Format(",",".",3,2),"Display is 1,23,45,678","12345678");
        Parse(us,"表示は 3,400 です","3400");
        Parse(us,"显示为 3,400","3400");
        Parse(CultureInfo.GetCultureInfo("en-US").NumberFormat,"Display is 1,234","1234");
        Parse(CultureInfo.GetCultureInfo("de-DE").NumberFormat,"Die Anzeige lautet 1.234","1234");
    }
    static void Negative(){
        var us=Format(",",".",3);
        foreach(string raw in new[]{null,"","0.","Display is 0 point","Display is .0","Display is 0.0","Display is 0.",
            "Display is 12.3","Display is 12.345","Display is 12,3","1,23,456","1'234","1 234",
            "1.234,567","1,,234","-0","−0","00","01","-01","--1","1-","1+","1%","1E2","∞","0 x 0",
            "Display is 1 2","Display is unknown 123","Display is 1 point 2","Display is 0 "," 0",
            "Display is 1\n","Display is 1\0","Display is 1\u200b","Display is \u202e12",
            "Display is 1e+03","Error 0","Expression is 0, Current input is 0","Display is 1234567890123",
            "Display is 1,234.00","Display is 1,23,456","Display is +12","表示は 0 ポイントです"})Parse(us,raw,null);
        var de=Format(".",",",3);
        foreach(string raw in new[]{"Die Anzeige lautet 0 Komma","Die Anzeige lautet 0,","0,1","12,345","12.34","1.234,56","0.000"})Parse(de,raw,null);
        Parse(Format("\u00a0",",",3),"L’affichage est 1\u202f23",null);
        Parse(Format(",",".",3,2),"1,234,567",null);
        Parse(Format(",",",",3),"1,234",null);
        Parse(Format("a",".",3),"1a234",null);
        foreach(string value in new[]{"","Expression is","Expression is ","Der Ausdruck lautet "})
            Test((bool)Call(host,"EmptyExpression",value),"empty expression");
        foreach(string value in new[]{"0 +","Expression is 0 +","Expression is +","123","Expression is \u2066",null})
            Test(!(bool)Call(host,"EmptyExpression",value),"pending operation");
    }
    static void Identity(){
        string family="Microsoft.WindowsCalculator_8wekyb3d8bbwe",full="Microsoft.WindowsCalculator_11.0.0.0_x64__8wekyb3d8bbwe";
        string apps=@"C:\Fixture\WindowsApps",root=Path.Combine(apps,full),image=Path.Combine(root,"CalculatorApp.exe");
        Test((bool)Call(access,"CalculatorImage",family,full,root,image,apps),"package");
        foreach(string path in new[]{image+".exe",root+@"\Calculator.exe",image.Replace("Fixture","Other"),
            root+@"\Nested\CalculatorApp.exe",image.Replace("8wekyb3d8bbwe","other"),root+@"\..\CalculatorApp.exe"})
            Test(!(bool)Call(access,"CalculatorImage",family,full,root,path,apps),"image");
        Test(!(bool)Call(access,"CalculatorImage","wrong",full,root,image,apps),"family");
        Test(!(bool)Call(access,"CalculatorImage",family,full+"0",root,image,apps),"full");
        Test(!(bool)Call(access,"CalculatorImage",family,full,root,image,apps+"2"),"location");
        Test((bool)Call(access,"CalculatorFrame","ApplicationFrameWindow",false,true),"frame");
        Test((bool)Call(access,"CalculatorFrame","Windows.UI.Core.CoreWindow",true,false),"core");
        Test((bool)Call(access,"CalculatorFrame","WinUIDesktopWin32WindowClass",true,false),"winui");
        Test(!(bool)Call(access,"CalculatorFrame","ApplicationFrameWindow",false,false),"untrusted frame");
        Test(!(bool)Call(access,"CalculatorFrame","Windows.UI.Core.CoreWindow",false,true),"unrelated");
        Test(!(bool)Call(access,"CalculatorFrame","Notepad",true,true),"wrong window");
        var h=new IntPtr(100);
        Test((bool)Call(access,"OneRoot",1,h,IntPtr.Zero),"first bind");
        Test((bool)Call(access,"OneRoot",1,h,h),"rebind");
        Test(!(bool)Call(access,"OneRoot",1,h,new IntPtr(101)),"changed");
        Test(!(bool)Call(access,"OneRoot",2,h,h),"ambiguous");
        Test(!(bool)Call(access,"OneRoot",0,h,h),"missing");
        Test(!(bool)Call(access,"OneRoot",1,IntPtr.Zero,IntPtr.Zero),"null hwnd");
    }
    public static void Main(string[] args){
        if(args.Length!=1)throw new ArgumentException("Pass the locally built SwarmActions.exe.");
        host=Assembly.LoadFrom(Path.GetFullPath(args[0])).GetType("Host",true);
        access=host.GetNestedType("Access",BindingFlags.NonPublic);
        Positive();Negative();Identity();
        Console.WriteLine("Passed {0} offline Calculator checks. No Windows providers exercised.",count);
    }
}
