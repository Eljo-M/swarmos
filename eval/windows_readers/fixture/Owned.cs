// SPDX-License-Identifier: MIT
// Disposable synthetic windows. No command-line targets, trust changes or input.
using System;
using System.Diagnostics;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;
sealed class Owned:Form {
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr mode);
    protected override bool ShowWithoutActivation{get{return true;}}
    protected override CreateParams CreateParams {get{var p=base.CreateParams;p.ExStyle|=0x08000080;return p;}}
    static int effects;
    [STAThread] static int Main(string[] args) {
        if(!Console.IsInputRedirected||!Console.IsOutputRedirected||args.Length!=1||(args[0]!="left"&&args[0]!="right"))return 2;
        if(!SetProcessDpiAwarenessContext(new IntPtr(-4)))return 3;
        var area=Screen.PrimaryScreen.WorkingArea;
        if(area.Width<1190||area.Height<480)return 4;
        bool right=args[0]=="right";
        Application.EnableVisualStyles();
        using(var f = new Owned()){
            f.Text=right?"Maple Reader Fixture":"Atlas Reader Fixture";
            // WS_EX_TOOLWINDOW already hides it from the taskbar. ShowInTaskbar=false
            // creates an invisible owner and the real reader correctly rejects owned dialogs.
            f.AutoScaleMode=AutoScaleMode.None;f.StartPosition=FormStartPosition.Manual;
            f.Bounds=new Rectangle(right?area.Right-590:area.Left+45,area.Top+45,545,332);
            f.Font=new Font("Segoe UI",10);
            f.Activated+=delegate{effects++;};
            string[] names={"Show grid","Show details","Notes","Show preview","Show ruler","Word wrap","Delete"};
            for(int i=0;i<names.Length;i++){
                Control c;
                if(i==2){
                    c=new TextBox();c.TextChanged+=delegate{effects++;};
                }else if(i==1||i==6){
                    c=new Button{Text=names[i]};c.Click+=delegate{effects++;};
                }else{
                    var box=new CheckBox{Text=names[i]};box.CheckedChanged+=delegate{effects++;};c=box;
                }
                c.AccessibleName=names[i];
                var x=right?new[]{315,20,295,32,206,325,30}[i]:new[]{24,30,25,310,305,299,17}[i];
                var y=right?new[]{22,63,113,153,175,225,229}[i]:new[]{20,75,137,16,85,142,215}[i];
                c.Bounds=new Rectangle(x,y,165,33);f.Controls.Add(c);
            }
            var timer=new System.Windows.Forms.Timer{Interval=180000};
            timer.Tick+=delegate{f.Close();};timer.Start();
            f.Shown+=delegate{
                Console.WriteLine("{0}|{1}|{2}",f.Handle.ToInt64(),Process.GetCurrentProcess().Id,Process.GetCurrentProcess().StartTime.ToUniversalTime().Ticks);
                Console.Out.Flush();
                var watch=new Thread(delegate(){
                    try{Console.ReadLine();if(!f.IsDisposed)f.BeginInvoke((Action)(()=>f.Close()));}catch{}
                });watch.IsBackground=true;watch.Start();
            };
            Application.Run(f);
        }
        Console.WriteLine("effects="+effects);
        return effects==0?0:8;
    }
}
