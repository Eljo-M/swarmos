// SPDX-License-Identifier: MIT
// Standalone offline MCP fixture. Use either the "stats" or "math" argument.
// Framework csc /nologo /platform:x64 /r:System.Web.Extensions.dll /out:work\devbuild\ReferenceTools.exe desktop\tests\mcp\ReferenceTools.cs
// Only stdin/stdout. No dynamic evaluation, filesystem, app or network access.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text;
using System.Web.Script.Serialization;
using Fields=System.Collections.Generic.Dictionary<string,object>;

static class ReferenceTools {
    static readonly JavaScriptSerializer Json=new JavaScriptSerializer{MaxJsonLength=524288,RecursionLimit=24};
    static bool stats,initialized,ready;
    static string Name{get{return stats?"text_stats":"calculate";}}
    static void Require(bool value){if(!value)throw new ArgumentException();}
    static object Description(){
        var props=new Fields();
        if(stats)props.Add("text",new {type="string",maxLength=16000});
        else{
            props.Add("left",new {type="number"});
            props.Add("right",new {type="number"});
            props.Add("operation",new {type="string",@enum=new[]{"add","subtract","multiply","divide"}});
        }
        return new{name=Name,description=stats?"Count words, lines and UTF-16 units in supplied text.":"Calculate one operation on two decimal numbers.",
            inputSchema=new{type="object",required=props.Keys.ToArray(),properties=props,additionalProperties=false},
            annotations=new{readOnlyHint=true,destructiveHint=false,idempotentHint=true,openWorldHint=false}};
    }
    static decimal Number(object v){
        Require(v is int||v is long||v is decimal||v is double);
        return Convert.ToDecimal(v,CultureInfo.InvariantCulture);
    }
    static object Tool(Fields parameters){
        Require((string)parameters["name"]==Name);
        var args=(Fields)parameters["arguments"];
        string reply;
        if(stats){
            var text=(string)args["text"];
            Require(args.Count==1&&text.Length<=16000);
            int words=text.Split((char[])null,StringSplitOptions.RemoveEmptyEntries).Length;
            int lines=text.Length==0?0:text.Replace("\r\n","\n").Replace('\r','\n').Count(c=>c=='\n')+1;
            reply=Json.Serialize(new{words=words,lines=lines,utf16=text.Length});
        }else{
            Require(args.Count==3);
            decimal x=Number(args["left"]),y=Number(args["right"]),value;
            switch((string)args["operation"]){
                case "add":value=x+y;break;
                case "subtract":value=x-y;break;
                case "multiply":value=x*y;break;
                case "divide":value=x/y;break;
                default:throw new ArgumentException();
            }
            reply=value.ToString(CultureInfo.InvariantCulture);
        }
        return new{content=new[]{new{type="text",text=reply}},isError=false};
    }
    static void Write(object response){Console.WriteLine(Json.Serialize(response));Console.Out.Flush();}
    static void Request(Fields request){
        Require((string)request["jsonrpc"]=="2.0");
        string method=(string)request["method"];
        if(!request.ContainsKey("id")){
            Require(method=="notifications/initialized"&&initialized&&!ready);
            ready=true;return;
        }
        object id=request["id"],result;
        Require(id is int||id is long);
        try{
            if(method=="initialize"&&!initialized){
                var protocol=(string)((Fields)request["params"])["protocolVersion"];
                Require(new[]{"2024-11-05","2025-03-26","2025-06-18","2025-11-25"}.Contains(protocol));
                result=new{protocolVersion=protocol,capabilities=new{tools=new{listChanged=false}},
                    serverInfo=new{name=stats?"local-stats":"local-math",version="1.0.0"}};
                initialized=true;
            }else if(method=="ping")result=new Fields();
            else if(ready&&method=="tools/list")result=new{tools=new[]{Description()}};
            else if(ready&&method=="tools/call")result=Tool((Fields)request["params"]);
            else{
                Write(new{jsonrpc="2.0",id=id,error=new{code=-32601,message="Method unavailable."}});
                return;
            }
        }catch{
            Write(new{jsonrpc="2.0",id=id,error=new{code=-32602,message="Invalid arguments."}});
            return;
        }
        Write(new{jsonrpc="2.0",id=id,result=result});
    }
    public static int Main(string[] args){
        if(args.Length!=1||!(args[0]=="stats"||args[0]=="math"))return 2;
        stats=args[0]=="stats";
        Console.InputEncoding=Console.OutputEncoding=new UTF8Encoding(false,true);
        string line;
        try{
            while((line=Console.ReadLine())!=null){
                Require(line.Length<=524288);
                Request((Fields)Json.DeserializeObject(line));
            }
            return 0;
        }catch{return 3;}
    }
}
