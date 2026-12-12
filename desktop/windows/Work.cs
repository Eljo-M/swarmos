// SPDX-License-Identifier: MIT
// One approved surface for verified work products. Payloads are plain text.
// Only Agent-N.txt is created here. Operator edits require a second decision.
using System;
using System.IO;
using System.Drawing;
using System.Text;
using System.Text.RegularExpressions;
using System.Globalization;
using System.Diagnostics;
using System.Collections.Generic;
using System.Linq;
using System.Windows.Forms;

static partial class Host {
    static readonly UTF8Encoding WorkUtf8=new UTF8Encoding(false,true);
    static bool PlainWorkText(string value){
        return !String.IsNullOrWhiteSpace(value)&&value.Length<=16000&&
            !value.Any(c=>Char.IsControl(c)&&c!='\t'&&c!='\n')&&
            !Regex.IsMatch(value,@"[\u061c\u200e\u200f\u2028-\u202e\u2066-\u2069\ufeff]");
    }
    // For structured views, reconstruct every emitted prefix from live cells.
    // No hidden source cell or filename is used to stand in for readback.
    sealed class WorkInput {
        public readonly string Role,Tool,Text,Title;
        public readonly bool FinalLf;
        public readonly List<string[]> Rows=new List<string[]>();
        public WorkInput(string role,string tool,string body){
            Ensure(Regex.IsMatch(role,@"\A[A-Za-z]{1,24}\z")&&PlainWorkText(body));
            Tool=tool;Role=role;Text=body;
            FinalLf=body.EndsWith("\n",StringComparison.Ordinal);
            var lines=body.Substring(0,body.Length-(FinalLf?1:0)).Split('\n');
            switch(tool){
                case "table":
                    Title="Table   ·   TSV";
                    Ensure(lines.Length>=2&&lines.Length<=13&&lines[0]=="column\tblank\tnumeric\tsum");
                    for(int i=1;i<lines.Length;i++){
                        var row=lines[i].Split('\t');
                        Ensure(row.Length==4&&row[0]==i.ToString(CultureInfo.InvariantCulture)&&
                            Regex.IsMatch(row[1],@"\A(?:[0-9]{1,4}|10000)\z")&&
                            Regex.IsMatch(row[2],@"\A(?:[0-9]{1,4}|10000)\z")&&
                            Int32.Parse(row[1])+Int32.Parse(row[2])<=10000&&
                            row[3].Length<=28&&Regex.IsMatch(row[3],@"\A(?:-?[0-9]+(?:\.[0-9]{1,6})?)?\z"));
                        Rows.Add(row);
                    }
                    break;
                case "inspect":
                    Title="File statistics";
                    Ensure(lines.Length==9&&lines[0].Length>0&&lines[1]=="");
                    Rows.Add(new[]{"File",lines[0]});
                    for(int i=2;i<lines.Length;i++){
                        var pair=lines[i].Split(new[]{" · "},StringSplitOptions.None);
                        Ensure(pair.Length==2&&pair.All(v=>v.Length>0));
                        Rows.Add(pair);
                    }
                    break;
                case "checklist":
                    Title="Checklist";
                    bool fence=false;
                    if(lines.Length<=256)foreach(string line in lines){
                        if(line.StartsWith("\x60\x60\x60",StringComparison.Ordinal))fence=!fence;
                        if(!fence&&(line.StartsWith("- [ ] ",StringComparison.Ordinal)||line.StartsWith("- [x] ",StringComparison.Ordinal)))
                            Rows.Add(new[]{line.Substring(3,1),line.Substring(6)});
                        else Rows.Add(new[]{"",line});
                    }
                    if(!Rows.Any(row=>row[0]!="")){Rows.Clear();Title="Checklist   ·   Text";}
                    break;
                case "mail":Title="Draft   ·   Unsent";break;
                case "mcp":Title="Tool response   ·   Text";break;
                case "report":Title="Report   ·   Text";break;
                case "page":Title="Page   ·   Text only";break;
                case "edit":Title=body.Contains("\n@@ -")?"Changes   ·   Copy":"Copy summary";break;
                default:throw new InvalidDataException();
            }
        }
    }
    // Keep edit decisions independent from visibility and frame timing. A
    // stale discard confirmation must never apply to a later revision.
    sealed class WorkReview {
        readonly WorkInput[] inputs;
        readonly string[] revisions;
        public bool Held { get; private set; }
        public bool DiscardPending { get; private set; }
        public WorkReview(WorkInput[] products){
            inputs=products;revisions=products.Select(p=>p.Text).ToArray();
        }
        public void Hold(){Held=true;}
        public bool Dirty(int slot){return revisions[slot]!=inputs[slot].Text;}
        public bool Changed {get{return Enumerable.Range(0,inputs.Length).Any(Dirty);}}
        public bool Valid(int slot){
            if(!Dirty(slot))return true;
            if(!PlainWorkText(revisions[slot]))return false;
            try{WorkUtf8.GetByteCount(revisions[slot]);return true;}
            catch(EncoderFallbackException){return false;}
        }
        public bool CanKeep {get{return Changed&&Enumerable.Range(0,inputs.Length).All(Valid);}}
        public void Change(int slot,string value){
            Ensure(inputs[slot].Tool=="mail"||(inputs[slot].Tool=="checklist"&&inputs[slot].Rows.Count>0));
            Hold();
            if(value!=revisions[slot])DiscardPending=false;
            revisions[slot]=value;
        }
        public bool Expired(long elapsed){return !Held&&!Changed&&elapsed>=8000;}
        public bool Close(bool explicitButton){
            if(!Changed)return true;
            if(explicitButton&&DiscardPending)return true;
            Hold();DiscardPending=true;return false;
        }
        public string[] Keep(Func<int,string> read){
            Ensure(CanKeep);
            var records=new List<string>();
            for(int i=0;i<inputs.Length;i++)if(Dirty(i)){
                string actual=read(i);
                Ensure(actual==revisions[i]);
                records.Add("review64|"+i+"|"+Convert.ToBase64String(WorkUtf8.GetBytes(actual)));
            }
            return records.ToArray();
        }
    }
    sealed class WorkPane : IWorkLane {
        readonly int slot;
        readonly WorkInput input;
        readonly Beacon cursor;
        readonly Control body;
        readonly RichTextBox text;
        readonly DataGridView grid;
        readonly Button action;
        readonly Label status;
        readonly string path;
        readonly Note owner;
        readonly WorkReview decisions;
        public Label Heading{get;private set;}
        bool ready,saved,reviewing,editing;
        int inserted,search;
        long due;
        Point buttonTarget;
        enum State{Open,Populate,Approach,Commit,Done}
        State state;
        public WorkPane(int index,WorkInput product,Panel panel,Metrics style,Note ownerForm,WorkReview review){
            slot=index;input=product;owner=ownerForm;
            decisions=review;
            path="Agent-"+(index+1)+".txt";
            cursor=new Beacon(product.Role,slot,panel,style);
            style.Prepare(panel);
            Heading=new LaneTitle(style,input.Role,input.Title,cursor.Accent);
            status=style.State();
            action=style.Save("Save copy",cursor.Accent);
            if(input.Rows.Count>0){
                grid=MakeGrid(style,panel.BackColor);
                body=grid;
            }else{
                text=new RichTextBox{ReadOnly=true,DetectUrls=false,EnableAutoDragDrop=false,AllowDrop=false,
                    BorderStyle=BorderStyle.None,ForeColor=Color.FromArgb(231,235,242),BackColor=panel.BackColor,
                    Font=input.Tool=="edit"?new Font("Consolas",style.Px(14),FontStyle.Regular,GraphicsUnit.Pixel):style.Type(14)};
                text.MaxLength=16000;text.TextChanged+=delegate{if(editing)ReviewStatus();};
                body=text;
            }
            body.Dock=DockStyle.Fill;body.AccessibleName=input.Role+" / "+input.Title;
            panel.Controls.Add(body);panel.Controls.Add(Heading);panel.Controls.Add(style.Footer(status,action));
            action.Click+=delegate{
                if(ready&&!saved){
                    string actual=Read();
                    Ensure(actual==input.Text);
                    byte[] data=WorkUtf8.GetBytes(actual);
                    using(var file=new FileStream(path,FileMode.CreateNew,FileAccess.Write,FileShare.None)){
                        file.Write(data,0,data.Length);file.Flush(true);
                    }
                    Ensure(File.ReadAllBytes(path).SequenceEqual(data));
                    saved=true;action.Text="Saved";action.Enabled=false;
                }else if(reviewing)ReviewAction();
            };
        }
        DataGridView MakeGrid(Metrics style,Color background){
            var g=new DataGridView{ReadOnly=true,AllowUserToAddRows=false,AllowUserToDeleteRows=false,
                AllowUserToResizeRows=false,AllowUserToResizeColumns=false,RowHeadersVisible=false,
                MultiSelect=false,BackgroundColor=background,BorderStyle=BorderStyle.None,Font=style.Type(13),
                AutoSizeColumnsMode=DataGridViewAutoSizeColumnsMode.Fill,EnableHeadersVisualStyles=false,
                ColumnHeadersHeightSizeMode=DataGridViewColumnHeadersHeightSizeMode.DisableResizing,
                ColumnHeadersHeight=style.Px(26),ColumnHeadersBorderStyle=DataGridViewHeaderBorderStyle.None,
                CellBorderStyle=DataGridViewCellBorderStyle.SingleHorizontal,GridColor=Color.FromArgb(47,54,66),
                ClipboardCopyMode=DataGridViewClipboardCopyMode.Disable,EditMode=DataGridViewEditMode.EditProgrammatically};
            g.RowTemplate.Height=style.Px(24);
            g.DefaultCellStyle.BackColor=background;g.DefaultCellStyle.ForeColor=Color.FromArgb(226,233,244);
            g.DefaultCellStyle.SelectionBackColor=Color.FromArgb(43,53,65);
            g.DefaultCellStyle.SelectionForeColor=cursor.Accent;
            g.ColumnHeadersDefaultCellStyle.BackColor=Color.FromArgb(36,42,51);
            g.ColumnHeadersDefaultCellStyle.ForeColor=Color.FromArgb(195,207,223);
            g.ColumnHeadersDefaultCellStyle.WrapMode=DataGridViewTriState.False;
            if(input.Tool=="checklist"){
                g.ColumnHeadersVisible=false;
                g.Columns.Add(new DataGridViewCheckBoxColumn{HeaderText="Done",Width=style.Px(30),
                    AutoSizeMode=DataGridViewAutoSizeColumnMode.None,SortMode=DataGridViewColumnSortMode.NotSortable});
                g.Columns.Add(new DataGridViewTextBoxColumn{HeaderText="Task",SortMode=DataGridViewColumnSortMode.NotSortable});
                g.CellClick+=delegate(object sender,DataGridViewCellEventArgs e){
                    if(!editing||e.RowIndex<0||e.ColumnIndex!=0)return;
                    var cell=g.Rows[e.RowIndex].Cells[0];
                    if(!(cell is DataGridViewCheckBoxCell))return;
                    cell.Value=!(bool)cell.Value;
                    g.Refresh();ReviewStatus();
                };
            }else{
                string[] titles=input.Tool=="table"?Headers:new[]{"Property","Value"};
                foreach(var title in titles)g.Columns.Add(new DataGridViewTextBoxColumn{
                    HeaderText=title,FillWeight=title=="sum"?135:title=="Value"?148:90,
                    SortMode=DataGridViewColumnSortMode.Programmatic});
                g.SortCompare+=delegate(object sender,DataGridViewSortCompareEventArgs e){
                    if(input.Tool=="table"&&e.Column.Index==0){
                        e.SortResult=Int32.Parse((string)e.CellValue1).CompareTo(Int32.Parse((string)e.CellValue2));e.Handled=true;
                    }
                };
            }
            return g;
        }
        string Read(){
            if(text!=null)return text.Text;
            var lines=new List<string>();
            if(input.Tool=="table")
                lines.Add(String.Join("\t",grid.Columns.Cast<DataGridViewColumn>().Select(c=>c.HeaderText)));
            foreach(DataGridViewRow row in grid.Rows){
                var cells=row.Cells;
                if(input.Tool=="table")lines.Add(String.Join("\t",cells.Cast<DataGridViewCell>().Select(c=>(string)c.Value)));
                else if(input.Tool=="inspect"){
                    if(row.Index==0){lines.Add((string)cells[1].Value);lines.Add("");}
                    else lines.Add((string)cells[0].Value+" · "+(string)cells[1].Value);
                }else{
                    var prefix=cells[0] is DataGridViewCheckBoxCell?((bool)cells[0].Value?"- [x] ":"- [ ] "):"";
                    lines.Add(prefix+(string)cells[1].Value);
                }
            }
            return String.Join("\n",lines)+(grid.Rows.Count==input.Rows.Count&&input.FinalLf?"\n":"");
        }
        Point Hit(Point point){
            Ensure(body.ClientRectangle.Contains(point));
            var physical=body.PointToScreen(point);
            Ensure(WindowFromPoint(physical)==body.Handle);
            return physical;
        }
        Point PopulateRows(){
            int end=Math.Min(input.Rows.Count,inserted+(input.Rows.Count+19)/20);
            while(inserted<end){
                var data=input.Rows[inserted];
                if(input.Tool=="checklist"){
                    int j=grid.Rows.Add();
                    var cells=grid.Rows[j].Cells;
                    if(data[0]=="")cells[0]=new DataGridViewTextBoxCell{Value=""};
                    else cells[0].Value=data[0]=="x";
                    cells[1].Value=data[1];
                }else grid.Rows.Add(data.Cast<object>().ToArray());
                inserted++;
            }
            int index=inserted-1,column=grid.Columns.Count-1;
            grid.CurrentCell=grid.Rows[index].Cells[column];grid.Refresh();
            var cell=Rectangle.Intersect(grid.ClientRectangle,grid.GetCellDisplayRectangle(column,index,true));
            Ensure(cell.Width>2&&cell.Height>2);
            return Hit(new Point(cell.Left+cell.Width/2,cell.Top+cell.Height/2));
        }
        Point PopulateText(){
            var value=input.Text;
            int count=input.Tool=="mail"?14:input.Tool=="edit"?8:10;
            int end=Math.Min(value.Length,inserted+Math.Max(12,(value.Length+count-1)/count));
            if(end<value.Length&&Char.IsHighSurrogate(value[end-1]))end++;
            text.AppendText(value.Substring(inserted,end-inserted));inserted=end;
            if(end==value.Length)StyleText();
            text.Select(text.TextLength,0);text.ScrollToCaret();text.Refresh();
            Point p=text.GetPositionFromCharIndex(text.TextLength);
            if(!text.ClientRectangle.Contains(p))p=text.GetPositionFromCharIndex(text.TextLength-1);
            if(p.Y+text.Font.Height/2<text.Height)p.Y+=text.Font.Height/2;
            return Hit(p);
        }
        void StyleText(){
            if(input.Tool=="mail")return;
            int start=0,styled=0;
            foreach(string line in input.Text.Split('\n')){
                bool addition=input.Tool=="edit"&&line.StartsWith("+",StringComparison.Ordinal);
                bool removal=input.Tool=="edit"&&line.StartsWith("-",StringComparison.Ordinal);
                if(line.Length>0&&(start==0||addition||removal||line.StartsWith("#",StringComparison.Ordinal)||line.StartsWith("@@",StringComparison.Ordinal))){
                    text.Select(start,line.Length);
                    text.SelectionColor=addition?Color.FromArgb(125,235,190):removal?Color.FromArgb(255,168,153):cursor.Accent;
                    if(++styled>=128)break;
                }
                start+=line.Length+1;
            }
        }
        public bool Advance(long now){
            cursor.Tick(now);
            if(state==State.Done)return true;
            if(now<due)return false;
            if(state==State.Open){
                Ensure(text!=null?text.TextLength==0:grid.Rows.Count==0);
                var point=Mid(body);Ensure(WindowFromPoint(point)==body.Handle);
                cursor.Aim(point,now,0);Event(slot,"open",point,"");
                state=State.Populate;
            }else if(state==State.Populate){
                var p=grid==null?PopulateText():PopulateRows();
                string actual=Read();
                Ensure(actual.Length>0&&input.Text.StartsWith(actual,StringComparison.Ordinal));
                int pace=grid!=null?PointerMotion.Inspect:input.Tool=="mail"?PointerMotion.Write:PointerMotion.Review;
                due=now+cursor.Aim(p,now,pace);
                Event(slot,"insert",p,actual);
                status.Text=grid!=null?inserted+" / "+input.Rows.Count+" rows":inserted+" / "+input.Text.Length;
                if(actual==input.Text)state=State.Approach;
            }else if(state==State.Approach){
                buttonTarget=Mid(action);
                due=now+cursor.Aim(buttonTarget,now,PointerMotion.Quick);state=State.Commit;
            }else{
                DisplayTarget.Active.CheckNotes(owner);
                Ensure(Mid(action)==buttonTarget&&WindowFromPoint(buttonTarget)==action.Handle);
                ready=true;action.PerformClick();Ensure(saved);
                Event(slot,"save",buttonTarget,input.Text);
                cursor.Checked(now);status.ForeColor=cursor.Accent;status.Text="Copy verified";
                state=State.Done;
            }
            return false;
        }
        bool descending;
        public string ReadEdit(){
            Ensure(reviewing&&editing);
            return Read();
        }
        public void Review(){
            Ensure(saved&&Read()==input.Text);
            cursor.ClearTarget();reviewing=true;action.Enabled=true;
            if(text!=null){
                text.Select(0,0);text.ScrollToCaret();
                action.Text=input.Tool=="mail"?"Edit draft":input.Tool=="edit"?"Next change":"Next section";
            }else{
                grid.CurrentCell=grid.Rows[0].Cells[grid.Columns.Count-1];
                grid.FirstDisplayedScrollingRowIndex=0;
                action.Text=input.Tool=="table"?"Sort ↓":input.Tool=="inspect"?"Show hash":"Edit checks";
            }
            status.Text=input.Tool=="mail"?"Unsent   ·   Copy verified":"Copy verified";
        }
        void ReviewStatus(){
            decisions.Change(slot,Read());
            bool dirty=decisions.Dirty(slot);
            if(input.Tool=="mail"){
                status.Text=!decisions.Valid(slot)?"Use 1–16,000 plain characters":dirty?"Edited   ·   Unsent":"Click text to edit";
            }else{
                int count=0,done=0;
                foreach(DataGridViewRow row in grid.Rows){
                    if(!(row.Cells[0] is DataGridViewCheckBoxCell))continue;
                    count++;if((bool)row.Cells[0].Value)done++;
                }
                status.Text=done+" of "+count+" checked"+(dirty?"   ·   Edited":"");
            }
        }
        void ReviewAction(){
            DisplayTarget.Active.CheckNotes(owner);
            decisions.Hold();
            if(input.Tool=="mail"||(input.Tool=="checklist"&&grid!=null)){
                owner.AllowEditing();editing=true;
                if(text!=null)text.ReadOnly=false;
                action.Text="Editing";action.Enabled=false;ReviewStatus();
            }else if(input.Tool=="table"){
                descending=!descending;
                grid.Sort(grid.Columns[0],descending?System.ComponentModel.ListSortDirection.Descending:
                    System.ComponentModel.ListSortDirection.Ascending);
                grid.FirstDisplayedScrollingRowIndex=0;
                action.Text=descending?"Sort ↑":"Sort ↓";
                status.Text=descending?"Column ↓   ·   View only":"Column ↑   ·   View only";
            }else if(input.Tool=="inspect"){
                grid.CurrentCell=grid.Rows[grid.Rows.Count-1].Cells[1];
                status.Text="SHA-256   ·   Source";
            }else{
                var lines=input.Text.Split('\n');
                for(int n=0;n<lines.Length;n++){
                    int i=(search+n)%lines.Length;
                    var line=lines[i];
                    bool match=input.Tool=="edit"?(line.StartsWith("+",StringComparison.Ordinal)||line.StartsWith("-",StringComparison.Ordinal)):
                        line.Length>0&&(i==0||lines[i-1]==""||line.StartsWith("#",StringComparison.Ordinal));
                    if(!match)continue;
                    int start=0;
                    for(int k=0;k<i;k++)start+=lines[k].Length+1;
                    text.HideSelection=false;text.Select(start,line.Length);text.ScrollToCaret();
                    search=i+1;status.Text="Line "+(i+1)+"   ·   View only";return;
                }
                status.Text="Summary only";
            }
        }
        public bool Visible(){return WindowFromPoint(Mid(body))==body.Handle&&(saved||WindowFromPoint(Mid(action))==action.Handle);}
        public void Hide(){cursor.Hide();}
        public void Finish(long now){cursor.ClearTarget();}
        public void Reflow(){
            cursor.ClearTarget();
            if(state==State.Commit)state=State.Approach;
            if(text!=null){text.Select(text.TextLength,0);text.ScrollToCaret();}
        }
        public void Dispose(){cursor.Dispose();}
    }
    static void TrackReview(Control control,Action touch,Action scroll){
        control.MouseDown+=delegate{touch();};
        control.MouseWheel+=delegate{scroll();};
        control.KeyDown+=delegate{touch();};
        foreach(Control child in control.Controls)TrackReview(child,touch,scroll);
    }
    static int Work(bool explicitDisplay){
        if(String.IsNullOrEmpty(Environment.GetEnvironmentVariable("SWARM_APPROVED_DISPLAY")))throw new DisplayUnavailable();
        int count=Int32.Parse(Console.ReadLine(),CultureInfo.InvariantCulture);
        Ensure(count>=1&&count<=4);
        var inputs=new WorkInput[count];
        for(int i=0;i<count;i++){
            string name=Console.ReadLine(),tool=Console.ReadLine(),encoded=Console.ReadLine();
            Ensure(encoded!=null&&encoded.Length<=64000);
            var raw=Convert.FromBase64String(encoded);
            Ensure(Convert.ToBase64String(raw)==encoded);
            inputs[i]=new WorkInput(name,tool,WorkUtf8.GetString(raw));
        }
        var target=DisplayTarget.Select(explicitDisplay);
        int cols=count>1?2:1,rows=count>2?2:1;
        var lanes=new List<IWorkLane>();
        var panes=new List<WorkPane>();
        using(var form=new Note()){
            form.StartPosition=FormStartPosition.Manual;form.AutoScaleMode=AutoScaleMode.None;
            form.FormBorderStyle=FormBorderStyle.FixedToolWindow;form.TopMost=true;
            form.Text="SwarmOS   /   Work review";form.BackColor=Color.FromArgb(15,18,23);
            var area=target.Work;
            var budget=MonitorLayout.LaneSize(area,count,target.Dpi);
            form.ClientSize=new Size(cols*budget.Width+16,rows*budget.Height+80);
            form.Bounds=MonitorLayout.Center(area,form.Size);
            var handle=form.Handle;
            budget=target.Measure(handle,count);
            var size=new Size(Math.Min(budget.Width,(count==1?630:530)*target.WindowDpi/96),
                Math.Min(budget.Height,(count<=2?385:315)*target.WindowDpi/96));
            if(size.Width<335||size.Height<191)throw new DisplayUnavailable();
            form.ClientSize=new Size(cols*size.Width+16,rows*size.Height+80);
            form.Bounds=MonitorLayout.Center(area,form.Size);
            target.CheckNotes(form);
            var tiles=new TileLayout(count,size);var style=new Metrics(size,target.WindowDpi);
            string normal=count>1?"SwarmOS   /   Work     ·     Drag titles to swap":"SwarmOS   /   Work";
            var close=style.Save("Stop   Esc",Color.White);close.Dock=DockStyle.None;
            close.Width=style.Px(95);close.Height=Math.Min(46,style.Px(32));
            close.Top=(64-close.Height)/2;close.Left=form.ClientSize.Width-close.Width-14;
            var keep=style.Save("Review",Color.FromArgb(135,238,206));keep.Dock=DockStyle.None;
            keep.Width=style.Px(115);keep.Height=close.Height;
            keep.Top=close.Top;keep.Left=close.Left-keep.Width-7;keep.Visible=false;
            var title=new Label{Text=normal,AutoEllipsis=true,Font=style.Type(13,true),ForeColor=Color.White,
                Bounds=new Rectangle(16,9,close.Left-26,44),TextAlign=ContentAlignment.MiddleLeft};
            form.Controls.Add(close);form.Controls.Add(keep);form.Controls.Add(title);
            bool done=false,reviewing=false;
            var decisions=new WorkReview(inputs);
            string[] confirmed=null;
            close.Click+=delegate{
                if(done)return;
                if(!decisions.Close(true)){close.Text="Confirm";return;}
                done=true;form.Enabled=false;
            };
            keep.Click+=delegate{
                if(!reviewing||done)return;
                decisions.Hold();
                if(decisions.CanKeep){
                    target.CheckNotes(form);
                    confirmed=decisions.Keep(i=>panes[i].ReadEdit());
                    done=true;form.Enabled=false;
                }
            };
            form.FormClosing+=delegate(object sender,FormClosingEventArgs e){
                if(e.CloseReason!=CloseReason.UserClosing)return;
                e.Cancel=true;
                if(!done&&decisions.Close(false)){done=true;form.Enabled=false;}
            };
            try{
                for(int i=0;i<count;i++){
                    var panel=new Panel{Bounds=tiles.Bounds(i)};
                    form.Controls.Add(panel);
                    var pane=new WorkPane(i,inputs[i],panel,style,form,decisions);
                    panes.Add(pane);lanes.Add(pane);
                }
                var drag=new TileDrag(form,tiles,lanes);
                form.Show();
                Ensure(SetWindowPos(handle,new IntPtr(-1),0,0,0,0,0x0053));
                form.Refresh();
                var origin=form.Location;
                var clock=Stopwatch.StartNew();var covered=new Stopwatch();
                while(true){
                    Frame();
                    if(done||!form.Visible)return 5;
                    target.CheckNotes(form);
                    if(origin!=form.Location){
                        origin=form.Location;
                        foreach(var lane in lanes)lane.Reflow();
                        continue;
                    }
                    if(drag.PauseFrame()){
                        clock.Stop();foreach(var lane in lanes)lane.Hide();
                        title.Text="Paused   ·   Drop on another pane to swap";continue;
                    }
                    if(!lanes.All(l=>l.Visible())){
                        if(!covered.IsRunning){
                            covered.Restart();clock.Stop();foreach(var lane in lanes)lane.Hide();
                            title.Text="Paused   ·   Uncover the window to resume";
                        }
                        if(covered.ElapsedMilliseconds>7000)return 10;
                        continue;
                    }
                    if(!clock.IsRunning){clock.Start();covered.Reset();title.Text=normal;}
                    bool all=true;
                    long now=clock.ElapsedMilliseconds;
                    foreach(var lane in lanes)if(!lane.Advance(now))all=false;
                    if(all)break;
                }
                drag.Finish();reviewing=true;
                foreach(var pane in panes)pane.Review();
                clock.Restart();
                // A wheel event can be routed to a window under the physical
                // pointer without a click. Allow more reading time, but only
                // an intentional review action holds the window indefinitely.
                TrackReview(form,decisions.Hold,clock.Restart);
                while(!done){
                    target.CheckNotes(form);
                    bool dirty=decisions.Changed,discard=decisions.DiscardPending;
                    if(decisions.Expired(clock.ElapsedMilliseconds))break;
                    close.Text=dirty?(discard?"Confirm":"Discard"):"Close";
                    keep.Visible=dirty||!decisions.Held;keep.Enabled=!dirty||decisions.CanKeep;
                    keep.Text=dirty?"Keep changes":"Review";
                    title.Width=(keep.Visible?keep.Left:close.Left)-26;
                    title.Text=dirty?(discard?"Confirm discard?":"Edits unsaved   ·   Esc discards"):
                        decisions.Held?"Copies verified   ·   Review":
                        "Closes in "+(8-clock.ElapsedMilliseconds/1000)+" s";
                    Frame();
                    if(!form.Visible)return 5;
                }
                if(confirmed!=null){
                    target.CheckNotes(form);
                    foreach(var record in confirmed)Console.WriteLine(record);
                    Console.Out.Flush();
                }
                return 0;
            }finally{foreach(var lane in lanes)lane.Dispose();}
        }
    }
}
