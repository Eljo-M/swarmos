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
    assert sys.argv[1]=='evaluate'
    options=dict(gguf_file='Qwen2.5-0.5B-Instruct-Q4_K_M.gguf',local_files_only=True,trust_remote_code=False)
    tok=AutoTokenizer.from_pretrained('/app/base',**options)
    emit('tokenizer',kind=type(tok).__name__,tokens={x:tok.encode(x,add_special_tokens=False) for x in ('report','page','mail','checklist','decline','A','B','C','D','E','<|im_start|>','<|im_end|>')})
    base,info=AutoModelForCausalLM.from_pretrained('/app/base',dtype=torch.float32,attn_implementation='eager',output_loading_info=True,**options)
    assert not any(info.get(k) for k in ('missing_keys','unexpected_keys','mismatched_keys','error_msgs'))
    cc=base.config
    assert (cc.model_type,cc.num_hidden_layers,cc.hidden_size,cc.num_attention_heads,cc.num_key_value_heads)==('qwen2',24,896,14,2)
    emit('loaded',kind=type(base).__name__,ff=cc.intermediate_size,vocab=cc.vocab_size,tied=cc.tie_word_embeddings,heads=cc.num_attention_heads,head_dim=cc.hidden_size//cc.num_attention_heads)
    raw=Path('/app/cases.json').read_bytes()
    assert hashlib.sha256(raw).hexdigest()==fixture_pin
    fixture=json.loads(raw)
    h={'batch':8}
    torch.use_deterministic_algorithms(True)
    letters='ABCDE'
    label_ids=[tok.encode(x,add_special_tokens=False) for x in letters]
    assert label_ids==[[i] for i in range(32,37)]
    heads=torch.arange(32,37)
    assert set(fixture)=={'system','prompts'} and len(fixture['prompts']) in (64,160)
    lm=peft.PeftModel.from_pretrained(base,'/app/adapter',is_trainable=False,local_files_only=True)
    lm.eval()
    assert not any(p.requires_grad for p in lm.parameters())
    block=base.model.layers[23]
    projection=block.mlp.down_proj
    norm=base.model.norm
    def ids(text):
        formatted='<|im_start|>system\n'+fixture['system']+'<|im_end|>\n<|im_start|>user\n'+text+'<|im_end|>\n<|im_start|>assistant\n'
        idx=tok.encode(formatted,add_special_tokens=False)
        assert len(idx)<224 and idx.count(151644)==3 and idx.count(151645)==2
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

    def predictions(hidden):
        scores=base.lm_head(hidden)
        return dict(labels=''.join(letters[i] for i in scores.index_select(-1,heads).argmax(-1).tolist()),
                    free_ids=scores.argmax(-1).tolist())
    with torch.no_grad():
        with lm.disable_adapter():
            features_x,original=features(list(enumerate(fixture['prompts'])),'evaluate')
            original_suffix=suffix(features_x)
            assert torch.allclose(original_suffix,original,atol=2e-4,rtol=1e-4)
            before=predictions(original_suffix)
        trained=suffix(features_x)
        after=predictions(trained)
        with lm.disable_adapter():
            assert torch.equal(suffix(features_x),original_suffix)
        assert torch.equal(suffix(features_x),trained)
        emit('paired',base=before,adapter=after,disabled=True,reenabled=True)
try:trial()
except Exception as e:
    emit('error',kind=type(e).__name__,line=traceback.extract_tb(e.__traceback__)[-1].lineno)
    sys.exit(1)
