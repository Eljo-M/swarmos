// SPDX-License-Identifier: MIT
// Headless regression for Office.CheckPackage. These small synthetic ZIPs
// exercise package policy only. The fixtures are never associated with Office.
using System;
using System.IO;
using System.IO.Compression;
using System.Reflection;
using System.Text;

static class OfficePackageTests {
    static MethodInfo check;
    static string root;
    static void Part(ZipArchive archive,string name,string xml) {
        using(var output=archive.CreateEntry(name).Open()){
            var data=Encoding.UTF8.GetBytes(xml);
            output.Write(data,0,data.Length);
        }
    }
    static void Expect(int slot,string name,string content,bool allowed) {
        var filename=Path.Combine(root,Guid.NewGuid().ToString("N")+".bin");
        using(var f=new FileStream(filename,FileMode.CreateNew,FileAccess.ReadWrite,
                                   FileShare.None,4096,FileOptions.DeleteOnClose)){
            using(var archive=new ZipArchive(f,ZipArchiveMode.Create,true)){
                if(slot==0)Part(archive,"xl/workbook.xml","<workbook/>");
                else Part(archive,"word/document.xml","<document/>");
                Part(archive,name,content);
            }
            f.Position=0;
            try{check.Invoke(null,new object[]{f,slot});}
            catch(TargetInvocationException e){
                if(allowed||!(e.InnerException is InvalidDataException ||
                             e.InnerException is System.Xml.XmlException ||
                             e.InnerException is InvalidOperationException ||
                             e.InnerException.GetType().Name=="Failure"))throw;
                return;
            }
            if(!allowed)throw new InvalidDataException("Unexpected active package part");
        }
    }
    public static int Main(string[] args) {
        try{
            if(args.Length!=1)throw new ArgumentException("Pass the compiled companion path.");
            string path=Path.GetFullPath(args[0]);
            if(path.StartsWith(@"\\",StringComparison.Ordinal)||Path.GetFileName(path)!="SwarmActions.exe")
                throw new InvalidDataException("Expected local companion");
            root=Path.Combine(Environment.CurrentDirectory,"work");
            if((File.GetAttributes(root)&FileAttributes.ReparsePoint)!=0)
                throw new InvalidDataException("Expected local scratch space");
            check=Assembly.Load(File.ReadAllBytes(path)).GetType("Host+Office",true)
                .GetMethod("CheckPackage",BindingFlags.NonPublic|BindingFlags.Static);
            const string sheet="xl/worksheets/sheet1.xml";
            Expect(0,sheet,"<worksheet><c t='s'><v>0001</v></c><c><v>-23.45</v></c></worksheet>",true);
            Expect(1,"word/styles.xml","<styles/>",true);
            foreach(string xml in new[]{"<f>1+1</f>","<formula/>","<f t='shared'/>","<x:f xmlns:x='urn:test'/>",
                "<definedName/>","<hyperlink/>","<!DOCTYPE x><x/>"})Expect(0,sheet,xml,false);
            foreach(string xml in new[]{"<instrText/>","<fldSimple/>","<fldChar/>","<altChunk/>","<hyperlink/>"})
                Expect(1,"word/settings.xml",xml,false);
            foreach(string name in new[]{"xl/vbaProject.bin","xl/activeX/item.xml","xl/embeddings/item.bin",
                "xl/connections.xml","xl/externalLinks/ext.xml","xl/macrosheets/sheet1.xml"})
                Expect(0,name,"<test/>",false);
            foreach(int slot in new[]{0,1}){
                Expect(slot,"[Content_Types].xml","<Override ContentType='application/macroEnabled.main+xml'/>",false);
                Expect(slot,"_rels/.rels","<Relationship TargetMode='External' Target='unused'/>",false);
                Expect(slot,"_rels/.rels","<Relationship Target='file:unused'/>",false);
            }
            Console.WriteLine("PASS two inert controls and 24 active package refusals. No Office instance created.");
            return 0;
        }catch(Exception e){
            Console.Error.WriteLine(e.GetBaseException().GetType().Name);
            return 1;
        }
    }
}
