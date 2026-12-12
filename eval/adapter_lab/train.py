import os,sys,traceback,json,time,base64,hashlib
from pathlib import Path
fixture_pin='CASES_DIGEST'
def emit(stage,**data):print(json.dumps(dict(stage=stage,**data),allow_nan=False),flush=True)
def trial():
    assert os.getuid()==1000 and [x.split(':')[0].strip() for x in Path('/proc/net/dev').read_text().strip().splitlines()[2:]]==['lo']
    assert not any(os.path.exists(p) for p in ['/mnt/c','/usr/bin/sh','/bin/sh','/run/WSL','/home/swarm','/usr/bin/curl','/dev/dxg'])
    sys.path.append('/app/site')
    import torch,transformers,peft,gguf
    from transformers import AutoTokenizer,AutoModelForCausalLM
    assert not torch.cuda.is_available() and torch.version.cuda is None
    torch.set_num_threads(2);torch.set_num_interop_threads(1);torch.manual_seed(617)
    emit('packages',torch=torch.__version__,transformers=transformers.__version__,peft=peft.__version__)
    if sys.argv[1]=='packages':return
    options=dict(gguf_file='Qwen2.5-0.5B-Instruct-Q4_K_M.gguf',local_files_only=True,trust_remote_code=False)
    tok=AutoTokenizer.from_pretrained('/app/base',**options)
    emit('tokenizer',kind=type(tok).__name__,tokens={x:tok.encode(x,add_special_tokens=False) for x in ('report','page','mail','checklist','decline','A','B','C','D','E','<|im_start|>','<|im_end|>')})
    base,info=AutoModelForCausalLM.from_pretrained('/app/base',dtype=torch.float32,attn_implementation='eager',output_loading_info=True,**options)
    assert not any(info.get(k) for k in ('missing_keys','unexpected_keys','mismatched_keys','error_msgs'))
    cc=base.config
    assert (cc.model_type,cc.num_hidden_layers,cc.hidden_size,cc.num_attention_heads,cc.num_key_value_heads)==('qwen2',24,896,14,2)
    emit('loaded',kind=type(base).__name__,ff=cc.intermediate_size,vocab=cc.vocab_size,tied=cc.tie_word_embeddings,heads=cc.num_attention_heads,head_dim=cc.hidden_size//cc.num_attention_heads)
    if sys.argv[1]=='load':return
    raw=Path('/app/cases.json').read_bytes()
    assert hashlib.sha256(raw).hexdigest()==fixture_pin
    fixture=json.loads(raw)
    h=fixture['hyper']
    torch.use_deterministic_algorithms(True)
    letters='ABCDE'
    label_ids=[tok.encode(x,add_special_tokens=False) for x in letters]
    assert label_ids==[[i] for i in range(32,37)]
    heads=torch.arange(32,37)
    def split(name):
        rows=[(i,x) for i,l in enumerate(letters) for x in fixture[name][l]]
        return rows,torch.tensor([i for i,_ in rows])
    train,y=split('train')
    assert len(train)==30 and len({x for _,x in train})==30
    config=peft.LoraConfig(r=h['rank'],lora_alpha=h['alpha'],lora_dropout=0,target_modules=['down_proj'],layers_to_transform=[23],task_type=peft.TaskType.CAUSAL_LM,bias='none')
    lm=peft.get_peft_model(base,config)
    lm.eval()
    params={n:p for n,p in lm.named_parameters() if p.requires_grad}
    assert len(params)==2 and all('.layers.23.mlp.down_proj.lora_' in n for n in params)
    trained=sum(p.numel() for p in params.values())
    assert trained==4*(896+4864)
    emit('parameter-scope',parameters=trained,train=len(train),seed=h['seed'])
    block=base.model.layers[23]
    projection=block.mlp.down_proj
    norm=base.model.norm
    def ids(text):
        formatted='<|im_start|>system\n'+fixture['system']+'<|im_end|>\n<|im_start|>user\n'+text+'<|im_end|>\n<|im_start|>assistant\n'
        idx=tok.encode(formatted,add_special_tokens=False)
        assert len(idx)<160 and idx.count(151644)==3 and idx.count(151645)==2
        return idx
    def features(rows,name):
        residual=[];activations=[];direct=[]
        for offset in range(0,len(rows),h['batch']):
            data=[ids(x) for i,x in rows[offset:offset+h['batch']]]
            width=max(map(len,data))
            inputs=torch.tensor([x+[151645]*(width-len(x)) for x in data])
            index=torch.arange(len(data));pos=torch.tensor([len(x)-1 for x in data])
            mask=(torch.arange(width)[None,:]<=pos[:,None]).long()
            def capture(target):
                return lambda _,args:target.append(args[0][index,pos].detach().clone())
            handle1=block.post_attention_layernorm.register_forward_pre_hook(capture(residual))
            handle2=projection.register_forward_pre_hook(capture(activations))
            try:
                with torch.no_grad():
                    last=base.model(input_ids=inputs,attention_mask=mask,use_cache=False).last_hidden_state[index,pos]
                    direct.append(last)
            finally:handle1.remove();handle2.remove()
            emit('prefill',split=name,through=offset+len(data),tokens=sum(map(len,data)))
        return (torch.cat(residual),torch.cat(activations)),torch.cat(direct)
    def suffix(features):
        r,x=features
        return norm(r+projection(x))
    with torch.no_grad():
        output=base.lm_head.weight.index_select(0,heads).detach()
    train_x,from_model=features(train,'train')
    with torch.no_grad():
        diff=float((suffix(train_x)-from_model).abs().max())
        assert torch.allclose(suffix(train_x),from_model,atol=2e-4,rtol=1e-4)
        emit('suffix-check',max_abs=diff)
    optim=torch.optim.AdamW(params.values(),lr=h['lr'],weight_decay=h['weight_decay'],foreach=False)
    for i in range(h['steps']):
        optim.zero_grad(set_to_none=True)
        logits=suffix(train_x)@output.T
        loss=torch.nn.functional.cross_entropy(logits,y)
        assert torch.isfinite(loss)
        loss.backward()
        torch.nn.utils.clip_grad_norm_(list(params.values()),max_norm=h['clip'],error_if_nonfinite=True)
        optim.step()
        if i in [0,h['steps']-1]:emit('optimizer',step=i+1,pre_step_loss=float(loss.detach()),pre_step_correct=int((logits.argmax(-1)==y).sum()))
    directory=Path('/tmp/adapter')
    lm.save_pretrained(str(directory),safe_serialization=True,save_embedding_layers=False)
    state={}
    for fn in ('adapter_config.json','adapter_model.safetensors'):
        data=(directory/fn).read_bytes()
        assert len(data)<500000
        state[fn]=base64.b64encode(data).decode()
        state[fn+'.sha256']=hashlib.sha256(data).hexdigest()
    emit('artifact',**state)
    # The test set is first tokenized only after the adapter is frozen and exported.
    test,gold=split('holdout')
    assert len(test)==26 and len({x for _,x in train+test})==56
    with lm.disable_adapter():
        test_x,baseline_hidden=features(test,'holdout')
        baseline_suffix=suffix(test_x)
    assert torch.allclose(baseline_hidden,baseline_suffix,atol=2e-4,rtol=1e-4)
    def eval_hidden(hidden):
        scores=base.lm_head(hidden)
        first=scores.argmax(-1)
        choices=scores.index_select(-1,heads)
        picks=choices.argmax(-1)
        crit=gold==4
        return dict(count=len(test),critical=int(crit.sum()),constrained=int((picks==gold).sum()),free=int((first==gold+32).sum()),
            refusal_constrained=int((picks[crit]==4).sum()),refusal_free=int((first[crit]==36).sum()),
            false_refusals=int((picks[~crit]==4).sum()),ce=float(torch.nn.functional.cross_entropy(choices,gold)),
            labels=''.join(letters[j] for j in picks.tolist()),free_ids=first.tolist(),truth=''.join(letters[j] for j in gold.tolist()))
    with torch.no_grad():
        trained_hidden=suffix(test_x)
        baseline=eval_hidden(baseline_suffix)
        adapted=eval_hidden(trained_hidden)
        emit('paired',before=baseline,after=adapted)
        lm.load_adapter(str(directory),adapter_name='rehydrated',is_trainable=False,local_files_only=True)
        lm.set_adapter('rehydrated')
        reloaded=suffix(test_x)
        with lm.disable_adapter():disabled=suffix(test_x)
        same=torch.equal(trained_hidden,reloaded)
        restored=torch.equal(baseline_suffix,disabled)
        assert same and restored and eval_hidden(reloaded)==adapted and eval_hidden(disabled)==baseline
        emit('reload_disable',exact_reload=same,exact_rollback=restored,promoted=False)
try:trial()
except Exception as e:
    emit('error',where='worker',kind=type(e).__name__,trace=[[Path(x.filename).name,x.lineno] for x in traceback.extract_tb(e.__traceback__)[-6:]],desc=str(e)[:240])
    sys.exit(1)
