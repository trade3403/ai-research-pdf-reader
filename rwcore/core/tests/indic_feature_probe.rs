use rwcore::*;
use IndicProbeKind as K;
use IndicFeatureEvidence as E;
const FONT:&[u8]=include_bytes!("fixtures/notosansdevanagari/NotoSansDevanagari[wdth,wght].ttf");
fn candidates(t:&str)->Vec<IndicFeatureCandidate>{
    devanagari_feature_candidates(t,&bundled_indic_properties().unwrap(),&bundled_script_properties().unwrap(),Default::default()).unwrap().candidates
}
#[test]fn indic_probe_candidate_ranges(){
    let c=candidates("र्क्ति क्षि");
    assert_eq!(c,vec![
        IndicFeatureCandidate{kind:K::Reph,scalar_start:0,scalar_end:2,base_candidate:4},
        IndicFeatureCandidate{kind:K::Half,scalar_start:2,scalar_end:4,base_candidate:4},
        IndicFeatureCandidate{kind:K::Half,scalar_start:7,scalar_end:9,base_candidate:9}]);
}
#[test]fn indic_probe_controls_and_terminal_deferred(){
    for t in ["र्\u{200d}क","र्\u{200c}क","क्त्","ि","कि","अ","A"]{assert!(candidates(t).is_empty(),"{t}");}
    let c=candidates("क़्त");assert_eq!(c[0].scalar_start,0);assert_eq!(c[0].scalar_end,3);assert_eq!(c[0].base_candidate,3);
}
fn fixture(tag:[u8;4],kind:u16,sub:&[u16])->Vec<u8>{
    let mut b=vec![0,1,0,0,0,0,0,0,0,0];
    fn w(b:&mut Vec<u8>,v:u16){b.extend(v.to_be_bytes());}
    fn set(b:&mut [u8],at:usize,v:usize){b[at..at+2].copy_from_slice(&(v as u16).to_be_bytes());}
    let at=b.len();set(&mut b,4,at);w(&mut b,1);b.extend(b"dev2");w(&mut b,8);
    for v in [4,0,0,0xffff,1,0]{w(&mut b,v);}
    let at=b.len();set(&mut b,6,at);w(&mut b,1);b.extend(tag);w(&mut b,8);
    for v in [0,1,0]{w(&mut b,v);}
    let at=b.len();set(&mut b,8,at);for v in [1,4,kind,0,1,8]{w(&mut b,v);}
    for &v in sub{w(&mut b,v);}b
}
fn source(t:&str)->(SourceRun,u32){
    let f=parse_font(FONT,Default::default()).unwrap();let c=parse_unicode_cmap(f.face(0).unwrap(),Default::default()).unwrap();
    (map_source_run(t,&c,false,Default::default()).unwrap(),u32::from(c.glyph_count()))
}
fn probe(b:&[u8],tag:[u8;4],r:&SourceRun,n:u32,t:&str,kind:K,i:usize,l:IndicProbeLimits)->Result<IndicProbeResult,Error>{
    let layout=parse_gsub_layout(b,Default::default())?;
    let plan=build_gsub_base_plan(&layout,*b"dev2",None,&[tag],Default::default())?.unwrap();
    let program=compile_gsub_plan_program(b,&plan,n,None,Default::default())?;
    probe_devanagari_feature(&layout,&program,r,t,&bundled_indic_properties()?,&bundled_script_properties()?,kind,i,l)
}
#[test]fn indic_probe_reph_actual_contraction_and_isolation(){
    let t="र्क र्क";let (r,n)=source(t);let a=r.glyphs()[0].glyph_id;let h=r.glyphs()[1].glyph_id;
    let b=fixture(*b"rphf",4,&[1,8,1,14,1,1,a,1,4,20,2,h]);
    let x=probe(&b,*b"rphf",&r,n,t,K::Reph,0,Default::default()).unwrap();
    assert_eq!(x.evidence,E::WholeRangeContraction);assert_eq!(x.masks.scalar_masks(),&[1,1,0,0,0,0,0]);
    assert_eq!(x.result.provenance.glyphs()[0].sources(),&[0,1]);
    assert_eq!(x.result.execution.expansion.execution.glyphs[0],20);
    assert_eq!(x.result.provenance.glyphs()[3].sources(),&[4]);
    assert_eq!(x.result.provenance.glyphs()[3].glyph_id,a);
}
#[test]fn indic_probe_half_actual_single_change_and_no_match(){
    let t="क्त क्त";let (r,n)=source(t);let a=r.glyphs()[0].glyph_id;
    let z=if a==20{21}else{20};
    let b=fixture(*b"half",1,&[2,8,1,z,1,1,a]);
    let x=probe(&b,*b"half",&r,n,t,K::Half,1,Default::default()).unwrap();
    assert_eq!(x.evidence,E::Changed);assert_eq!(x.masks.scalar_masks(),&[0,0,0,0,1,1,0]);
    assert_eq!(x.result.execution.expansion.execution.glyphs[0],a);
    assert_eq!(x.result.execution.expansion.execution.glyphs[4],z);
    let b=fixture(*b"half",1,&[2,8,1,a,1,1,a]);
    assert_eq!(probe(&b,*b"half",&r,n,t,K::Half,0,Default::default()).unwrap().evidence,E::Unchanged);
}
#[test]fn indic_probe_invalid_and_budget(){
    let t="क्त";let (r,n)=source(t);let a=r.glyphs()[0].glyph_id;
    let b=fixture(*b"half",1,&[2,8,1,20,1,1,a]);
    assert!(matches!(probe(&b,*b"half",&r,n,t,K::Reph,0,Default::default()),Err(Error::Invalid(_))));
    assert!(matches!(probe(&b,*b"half",&r,n,t,K::Half,1,Default::default()),Err(Error::Invalid(_))));
    assert!(matches!(probe(&b,*b"half",&r,n,"ख्त",K::Half,0,Default::default()),Err(Error::Invalid(_))));
    let bad=fixture(*b"liga",1,&[2,8,1,20,1,1,a]);
    assert!(matches!(probe(&bad,*b"liga",&r,n,t,K::Half,0,Default::default()),Err(Error::Unsupported(_))));
    assert!(matches!(probe(&b,*b"half",&r,n,t,K::Half,0,IndicProbeLimits{max_evidence_work:8,..Default::default()}),Err(Error::Limit(_))));
    assert!(probe(&b,*b"half",&r,n,t,K::Half,0,IndicProbeLimits{max_evidence_work:9,..Default::default()}).is_ok());
}
#[test]fn indic_probe_retained_native_dev2(){
    let f=parse_font(FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let p=bundled_indic_properties().unwrap();let s=bundled_script_properties().unwrap();
    let mut report=String::new();
    for (t,k) in [("र्क",K::Reph),("क्त",K::Half)]{
        let x=probe_font_face_devanagari(face,t,&p,&s,*b"dev2",None,k,0,Default::default(),Default::default()).unwrap();
        assert_eq!(x.candidate.kind,k);assert_eq!(x.masks.scalar_masks(),&[1,1,0]);
        assert_eq!(x.result.provenance.glyphs().last().unwrap().sources(),&[2]);
        report.push_str(&format!("INDIC_NATIVE_PROBE {t} {k:?} {:?} ids={:?}\n",x.evidence,x.result.execution.expansion.execution.glyphs));
    }
    let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/indic-native-probe.txt");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();std::fs::write(path,report).unwrap();
}

fn placement(b:&[u8],t:&str)->Result<(IndicProbeResult,IndicRephPlacement),Error>{
    let (r,n)=source(t);let layout=parse_gsub_layout(b,Default::default())?;
    let plan=build_gsub_base_plan(&layout,*b"dev2",None,&[*b"rphf"],Default::default())?.unwrap();
    let program=compile_gsub_plan_program(b,&plan,n,None,Default::default())?;
    plan_isolated_reph_after_base(&layout,&program,&r,t,&bundled_indic_properties()?,&bundled_script_properties()?,Default::default())
}
#[test]fn indic_reph_placement_actual_prefix_and_base(){
    let (r,_)=source("र्क");let a=r.glyphs()[0].glyph_id;let h=r.glyphs()[1].glyph_id;
    let b=fixture(*b"rphf",4,&[1,8,1,14,1,1,a,1,4,20,2,h]);
    let (x,p)=placement(&b,"र्क").unwrap();
    assert_eq!(p.order,vec![1,0]);assert_eq!(p.inverse,vec![1,0]);
    assert_eq!((p.reph_glyph,p.base_glyph),(0,1));
    let mut ledger=x.result.provenance;let before=ledger.glyphs().to_vec();
    ledger.reorder(&p.order).unwrap();assert_eq!(ledger.glyphs(),&[before[1].clone(),before[0].clone()]);
    assert_eq!(ledger.glyphs()[0].sources(),&[2]);assert_eq!(ledger.glyphs()[1].sources(),&[0,1]);
}
#[test]fn indic_reph_placement_reject_noncontraction_and_complex(){
    let (r,_)=source("र्क");let a=r.glyphs()[0].glyph_id;let h=r.glyphs()[1].glyph_id;
    let single=fixture(*b"rphf",1,&[2,8,1,20,1,1,a]);
    assert!(matches!(placement(&single,"र्क"),Err(Error::Unsupported(_))));
    let b=fixture(*b"rphf",4,&[1,8,1,14,1,1,a,1,4,20,2,h]);
    for t in ["र्कि","र्क्त","र्क र्क"]{
        assert!(matches!(placement(&b,t),Err(Error::Unsupported(_))),"{t}");
    }
}
#[test]fn indic_native_reph_placement_evidence_gate(){
    let f=parse_font(FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let p=bundled_indic_properties().unwrap();let s=bundled_script_properties().unwrap();
    let x=probe_font_face_devanagari(face,"र्क",&p,&s,*b"dev2",None,K::Reph,0,Default::default(),Default::default()).unwrap();
    let y=plan_font_face_isolated_reph(face,"र्क",&p,&s,*b"dev2",None,Default::default(),Default::default());
    if x.evidence==E::WholeRangeContraction{
        let (result,placement)=y.unwrap();
        assert_eq!(placement.order,vec![1,0]);
        assert_eq!(result.result.execution,x.result.execution);
    }else{assert!(matches!(y,Err(Error::Unsupported(_))));}
}


fn half_chain_fixture(t:&str,kind:u16,sub:&[u16],l:IndicProbeLimits)->Result<MaskedGsubResult,Error>{
    let (r,n)=source(t);let b=fixture(*b"half",kind,sub);
    let layout=parse_gsub_layout(&b,Default::default())?;
    let plan=build_gsub_base_plan(&layout,*b"dev2",None,&[*b"half"],Default::default())?.unwrap();
    let program=compile_gsub_plan_program(&b,&plan,n,None,Default::default())?;
    probe_devanagari_half_chain(&layout,&program,&r,t,&bundled_indic_properties()?,&bundled_script_properties()?,l)
}
#[test]fn half_chain_exact_partition_and_base(){
    let t="क्क्त";let (r,_)=source(t);let a=r.glyphs()[0].glyph_id;let h=r.glyphs()[1].glyph_id;
    let sub=[1,8,1,14,1,1,a,1,4,20,2,h];
    let x=half_chain_fixture(t,4,&sub,Default::default()).unwrap();
    assert_eq!(x.execution.expansion.execution.glyphs,vec![20,20,r.glyphs()[4].glyph_id]);
    assert_eq!(x.glyph_masks,vec![1,1,0]);
    for (i,g) in x.provenance.glyphs().iter().enumerate(){
        if i<2{assert_eq!(g.sources(),&[2*i,2*i+1]);}else{assert_eq!(g.sources(),&[4]);}
    }
    assert!(matches!(half_chain_fixture(t,4,&sub,IndicProbeLimits{max_evidence_work:0,..Default::default()}),Err(Error::Limit(_))));
}
#[test]fn half_chain_reject_partial_and_cross_candidate(){
    let (r,_)=source("क्क्त");let a=r.glyphs()[0].glyph_id;let h=r.glyphs()[1].glyph_id;
    let partial=[2,8,1,20,1,1,a];
    assert!(matches!(half_chain_fixture("क्क्त",1,&partial,Default::default()),Err(Error::Unsupported(_))));
    let cross=[1,8,1,14,1,1,a,1,4,20,4,h,a,h];
    assert!(matches!(half_chain_fixture("क्क्त",4,&cross,Default::default()),Err(Error::Unsupported(_))));
    let sub=[1,8,1,14,1,1,a,1,4,20,2,h];
    assert!(matches!(half_chain_fixture("क्त",4,&sub,Default::default()),Err(Error::Unsupported(_))));
}


#[test]fn mixed_chain_native_feature_masks_and_partition(){
    let f=parse_font(FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let b=face.table(*b"GSUB").unwrap();
    let layout=parse_gsub_layout(b,Default::default()).unwrap();
    let plan=build_gsub_base_plan(&layout,*b"dev2",None,&[*b"rphf",*b"half"],Default::default()).unwrap().unwrap();
    let p=bundled_indic_properties().unwrap();let s=bundled_script_properties().unwrap();
    let (_,n)=source("र्क्त");
    let gd=face.table(*b"GDEF").map(|b|parse_gdef_with_mark_set_limits(b,n,Default::default(),Default::default()).unwrap());
    let program=compile_gsub_plan_program(b,&plan,n,gd.as_ref(),Default::default()).unwrap();
    let mut report=String::new();
    for t in ["र्क्त","र्क्क्त","र्स्त"]{
        let (r,_)=source(t);
        match probe_devanagari_mixed_chain(&layout,&program,&r,t,&p,&s,Default::default()){
            Ok(x)=>{
                let n=r.scalars().len();let count=(n-1)/2;
                assert_eq!(x.provenance.glyphs().len(),count+1);
                for (i,g) in x.provenance.glyphs()[..count].iter().enumerate(){assert_eq!(g.sources(),&[2*i,2*i+1]);}
                assert_eq!(x.provenance.glyphs()[count].sources(),&[n-1]);
                assert_eq!(x.provenance.glyphs()[count].glyph_id,r.glyphs()[n-1].glyph_id);
                report.push_str(&format!("MIXED_CHAIN_NATIVE {t} admitted ids={:?}\n",x.execution.expansion.execution.glyphs));
            }
            Err(Error::Unsupported(reason))=>report.push_str(&format!("MIXED_CHAIN_NATIVE {t} excluded {reason}\n")),
            Err(e)=>panic!("unexpected mixed chain error: {e:?}"),
        }
    }
    for t in ["र्क","क्क्त","र्क्ति","र्क्त्","र्क्त क्त"]{
        let (r,_)=source(t);
        assert!(matches!(probe_devanagari_mixed_chain(&layout,&program,&r,t,&p,&s,Default::default()),Err(Error::Unsupported(_))),"{t}");
    }
    let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/mixed-chain-native.txt");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();std::fs::write(path,report).unwrap();
}


#[test]fn mixed_prebase_matra_native_nominal_partition(){
    let f=parse_font(FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let b=face.table(*b"GSUB").unwrap();let layout=parse_gsub_layout(b,Default::default()).unwrap();
    let plan=build_gsub_base_plan(&layout,*b"dev2",None,&[*b"rphf",*b"half"],Default::default()).unwrap().unwrap();
    let p=bundled_indic_properties().unwrap();let s=bundled_script_properties().unwrap();
    let (_,n)=source("र्क्ति");
    let gd=face.table(*b"GDEF").map(|b|parse_gdef_with_mark_set_limits(b,n,Default::default(),Default::default()).unwrap());
    let program=compile_gsub_plan_program(b,&plan,n,gd.as_ref(),Default::default()).unwrap();
    for (t,prefix) in [("र्क्ति",vec![506,232,71]),("र्क्क्ति",vec![506,232,232,71]),("र्स्ति",vec![506,256,71])]{
        let (r,_)=source(t);let n=r.scalars().len();
        let x=probe_devanagari_mixed_prebase_matra(&layout,&program,&r,t,&p,&s,Default::default()).unwrap();
        let mut expected=prefix;expected.push(r.glyphs()[n-1].glyph_id);
        assert_eq!(x.execution.expansion.execution.glyphs,expected);
        let g=x.provenance.glyphs();let k=g.len()-2;
        for (i,v) in g[..k].iter().enumerate(){assert_eq!(v.sources(),&[2*i,2*i+1]);}
        assert_eq!(g[k].sources(),&[n-2]);assert_eq!(g[k+1].sources(),&[n-1]);
        assert_eq!(x.glyph_masks[k..], [0,0]);
    }
    for t in ["र्क्त","र्क्ता","र्क्तिि","र्कि","क्क्ति","र्क्ति क्त"]{
        let (r,_)=source(t);
        assert!(matches!(probe_devanagari_mixed_prebase_matra(&layout,&program,&r,t,&p,&s,Default::default()),Err(Error::Unsupported(_))),"{t}");
    }
}


// Independent native inventory: read the raw FeatureList and LookupList,
// then compare selected LangSys roots with the parsed plan. No claim that
// a lookup is applicable to a particular matra merely from its type.
#[test]fn native_matra_context_feature_inventory(){
    let f=parse_font(FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let b=face.table(*b"GSUB").unwrap();
    let u=|at:usize|usize::from(u16::from_be_bytes([b[at],b[at+1]]));
    let fl=u(6);let ll=u(8);
    let layout=parse_gsub_layout(b,Default::default()).unwrap();
    let mut report=String::new();
    for tag in [*b"pres",*b"abvs",*b"blws",*b"psts",*b"haln",*b"calt"]{
        let name=std::str::from_utf8(&tag).unwrap();
        let plan=build_gsub_base_plan(&layout,*b"dev2",None,&[tag],Default::default()).unwrap().unwrap();
        let mut raw=Vec::new();
        for i in 0..u(fl){
            let at=fl+2+6*i;
            if b[at..at+4]!=tag{continue;}
            let ft=fl+u(at+4);
            for j in 0..u(ft+2){let id=u(ft+4+2*j);assert!(id<u(ll));raw.push(id);}
        }
        let mut roots=Vec::new();
        for &id in &plan.features{
            let id=id as usize;
            assert!(id<u(fl));
            let at=fl+2+6*id;
            if b[at..at+4]!=tag{continue;}
            let ft=fl+u(at+4);
            for j in 0..u(ft+2){
                let root=u(ft+4+2*j);assert!(raw.contains(&root));
                assert!(plan.lookups.iter().any(|x|x.index as usize==root));
                let lookup=ll+u(ll+2+2*root);
                roots.push((root,u(lookup),u(lookup+2),u(lookup+4)));
            }
        }
        assert_eq!(roots.is_empty(),plan.unavailable_tags.contains(&tag));
        report.push_str(&format!("MATRA_CONTEXT {name} raw={raw:?} selected={roots:?}\n"));
    }
    let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/matra-context-native.txt");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();std::fs::write(path,report).unwrap();
}


#[test]fn prebase_matra_variant_single_scope_oracle(){
    let (_,n)=source("र्क्ति");
    for (tag,from,to,accepted) in [(*b"pres",20,22,true),(*b"pres",21,22,false),(*b"half",20,22,false)]{
        let b=fixture(tag,1,&[2,8,1,to,1,1,from]);
        let layout=parse_gsub_layout(&b,Default::default()).unwrap();
        let plan=build_gsub_base_plan(&layout,*b"dev2",None,&[tag],Default::default()).unwrap().unwrap();
        let program=compile_gsub_plan_program(&b,&plan,n,None,Default::default()).unwrap();
        let result=probe_prebase_matra_variant(&layout,&program,&[20,21,23],Default::default());
        if accepted{assert_eq!(result.unwrap(),22);}else{assert!(matches!(result,Err(Error::Unsupported(_))));}
    }
}
#[test]fn native_prebase_matra_variant_scope(){
    let f=parse_font(FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let b=face.table(*b"GSUB").unwrap();let layout=parse_gsub_layout(b,Default::default()).unwrap();
    let (_,n)=source("र्क्ति");
    let gd=face.table(*b"GDEF").map(|b|parse_gdef_with_mark_set_limits(b,n,Default::default(),Default::default()).unwrap());
    let plan=build_gsub_base_plan(&layout,*b"dev2",None,&[*b"pres"],Default::default()).unwrap().unwrap();
    let program=compile_gsub_plan_program(b,&plan,n,gd.as_ref(),Default::default()).unwrap();
    let mut report=String::new();
    for (t,tail,expected) in [("र्क्ति",vec![232,71,506],555),("र्क्क्ति",vec![232,232,71,506],556),("र्स्ति",vec![256,71,506],553)]{
        let (r,_)=source(t);let nominal=r.glyphs().last().unwrap().glyph_id;
        let mut ids=vec![nominal];ids.extend(tail);
        match probe_prebase_matra_variant(&layout,&program,&ids,Default::default()){
            Ok(v)=>{assert_eq!(nominal,32);assert_eq!(v,expected);report.push_str(&format!("MATRA_VARIANT {t} nominal={nominal} selected={v}\n"));},
            Err(Error::Unsupported(reason))=>panic!("previously admitted matra variant {t}: {reason}"),
            Err(e)=>panic!("unexpected matra variant error: {e:?}"),
        }
    }
    // C4.6h12i: isolate post-reorder feature effects, including the
    // tail Reph. Do not change the restricted production selector yet.
    for (t,initial) in [("र्क्ति",vec![32,232,71,506]),("र्क्क्ति",vec![32,232,232,71,506]),("र्स्ति",vec![32,256,71,506])]{
        let mut current=initial.clone();
        for tag in [*b"pres",*b"abvs",*b"blws",*b"psts",*b"haln",*b"calt"]{
            let name=std::str::from_utf8(&tag).unwrap();
            let p=build_gsub_base_plan(&layout,*b"dev2",None,&[tag],Default::default()).unwrap().unwrap();
            if p.unavailable_tags.contains(&tag){
                report.push_str(&format!("VARIANT_STAGE {t} {name} unavailable\n"));continue;
            }
            let p=compile_gsub_plan_program(b,&p,n,gd.as_ref(),Default::default()).unwrap();
            match execute_gsub_program(&p,&current,&[],Default::default()){
                Ok(out)=>{
                    let ids=out.expansion.execution.glyphs;
                    report.push_str(&format!("VARIANT_STAGE {t} {name} before={current:?} after={ids:?}\n"));
                    if ids.len()!=current.len(){
                        report.push_str(&format!("VARIANT_STAGE {t} structural edit; stop\n"));break;
                    }
                    current=ids;
                }
                Err(Error::Unsupported(reason))=>{
                    report.push_str(&format!("VARIANT_STAGE {t} {name} excluded {reason}\n"));break;
                }
                Err(e)=>panic!("native variant stage {name} {t}: {e:?}"),
            }
        }
        report.push_str(&format!("VARIANT_FINAL {t} {current:?}\n"));
    }
    let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/matra-variant-native.txt");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();std::fs::write(path,report).unwrap();
}


// Independent hand-encoded Type 6 format 3: input [20], lookahead [21],
// action at input index 0 invokes a Type 1 substitution 20 -> 22.
fn matra_context_fixture()->Vec<u8>{
    let mut b=vec![0,1,0,0,0,0,0,0,0,0];
    fn w(b:&mut Vec<u8>,v:u16){b.extend(v.to_be_bytes());}
    fn set(b:&mut [u8],at:usize,v:usize){b[at..at+2].copy_from_slice(&(v as u16).to_be_bytes());}
    let at=b.len();set(&mut b,4,at);w(&mut b,1);b.extend(b"dev2");w(&mut b,8);
    for v in [4,0,0,0xffff,1,0]{w(&mut b,v);}
    let at=b.len();set(&mut b,6,at);w(&mut b,1);b.extend(b"pres");w(&mut b,8);
    for v in [0,1,0]{w(&mut b,v);}
    let at=b.len();set(&mut b,8,at);for v in [2,6,0]{w(&mut b,v);}
    for v in [6,0,1,8,3,0,1,18,1,24,1,0,1,1,1,20,1,1,21]{w(&mut b,v);}
    let second=b.len()-at;set(&mut b,at+4,second);
    for v in [1,0,1,8,2,8,1,22,1,1,20]{w(&mut b,v);}
    b
}
#[test]fn matra_variant_chained_context_oracle(){
    let (_,n)=source("र्क्ति");let b=matra_context_fixture();
    let layout=parse_gsub_layout(&b,Default::default()).unwrap();
    let plan=build_gsub_base_plan(&layout,*b"dev2",None,&[*b"pres"],Default::default()).unwrap().unwrap();
    let program=compile_gsub_plan_program(&b,&plan,n,None,Default::default()).unwrap();
    for (ids,expected) in [(&[20,21,23][..],22),(&[20,23,21],20),(&[20,23],20),(&[22,21],22)]{
        assert_eq!(probe_prebase_matra_variant(&layout,&program,ids,Default::default()).unwrap(),expected);
    }
    let mut l=GsubProgramExecLimits::default();l.expansion.context.max_glyphs=1;
    assert!(matches!(probe_prebase_matra_variant(&layout,&program,&[20,21],l),Err(Error::Limit(_))));
}


#[test]fn mixed_matra_opt_in_native_ligature_history(){
    let f=parse_font(FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let b=face.table(*b"GSUB").unwrap();let layout=parse_gsub_layout(b,Default::default()).unwrap();
    let plan=build_gsub_base_plan(&layout,*b"dev2",None,&[*b"rphf",*b"half"],Default::default()).unwrap().unwrap();
    let p=bundled_indic_properties().unwrap();let s=bundled_script_properties().unwrap();
    let (_,n)=source("र्क्ति");
    let gd=face.table(*b"GDEF").map(|b|parse_gdef_with_mark_set_limits(b,n,Default::default(),Default::default()).unwrap());
    let program=compile_gsub_plan_program(b,&plan,n,gd.as_ref(),Default::default()).unwrap();
    for t in ["र्क्ति","र्क्क्ति","र्स्ति"]{
        let (r,_)=source(t);
        let old=probe_devanagari_mixed_prebase_matra(&layout,&program,&r,t,&p,&s,Default::default()).unwrap();
        let new=probe_devanagari_mixed_prebase_matra_with_ligature_trace(&layout,&program,&r,t,&p,&s,Default::default(),Default::default()).unwrap();
        assert_eq!(old.execution.expansion.execution.glyphs,new.execution.expansion.execution.glyphs);
        assert_eq!(old.glyph_masks,new.glyph_masks);
        let (events,_)=new.provenance.ligature_trace_stats().unwrap();
        let count=(r.scalars().len()-2)/2;
        assert_eq!(events as usize,count);
        for (i,g) in new.provenance.glyphs().iter().enumerate(){
            assert_eq!(g.sources(),old.provenance.glyphs()[i].sources());
            if i<count{
                let lineage=g.ligature_lineage().unwrap();
                assert!(!lineage.ambiguous());
                assert_eq!(lineage.components(),&[vec![2*i],vec![2*i+1]]);
            }else{assert!(g.ligature_lineage().is_none());}
        }
        assert!(matches!(probe_devanagari_mixed_prebase_matra_with_ligature_trace(&layout,&program,&r,t,&p,&s,
            Default::default(),LigatureTraceLimits{max_events:0,..Default::default()}),Err(Error::Limit(_))));
    }
}


// Exercise actual post-reorder structural edits without discarding source
// history. Report the real pres output before extending the joint policy.
#[test]fn native_pres_continues_existing_reordered_lineage(){
    let f=parse_font(FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let b=face.table(*b"GSUB").unwrap();let layout=parse_gsub_layout(b,Default::default()).unwrap();
    let p=bundled_indic_properties().unwrap();let s=bundled_script_properties().unwrap();
    let text="र्त्ति";let (r,n)=source(text);
    let gd=parse_gdef_with_mark_set_limits(face.table(*b"GDEF").unwrap(),n,Default::default(),Default::default()).unwrap();
    let plan=build_gsub_base_plan(&layout,*b"dev2",None,&[*b"rphf",*b"half"],Default::default()).unwrap().unwrap();
    let program=compile_gsub_plan_program(b,&plan,n,Some(&gd),Default::default()).unwrap();
    let result=probe_devanagari_mixed_prebase_matra_with_ligature_trace(&layout,&program,&r,text,&p,&s,Default::default(),Default::default()).unwrap();
    let mut ledger=result.provenance;let count=ledger.glyphs().len();
    let mut order=vec![count-1];order.extend(1..count-1);order.push(0);
    ledger.reorder(&order).unwrap();
    let before=ledger.glyphs().iter().map(|g|g.glyph_id).collect::<Vec<_>>();
    let plan=build_gsub_base_plan(&layout,*b"dev2",None,&[*b"pres"],Default::default()).unwrap().unwrap();
    let pres=compile_gsub_plan_program(b,&plan,n,Some(&gd),Default::default()).unwrap();
    let ordinary=execute_gsub_program(&pres,&before,&[],Default::default()).unwrap();
    let mut limited=GsubProgramExecLimits::default();
    limited.expansion.context.max_glyphs=before.len()-1;
    assert!(matches!(execute_gsub_program_on_provenance(&pres,ledger.clone(),&[],limited),Err(Error::Limit(_))));
    let prior_events=ledger.ligature_trace_stats().unwrap().0;
    let (out,ledger)=execute_gsub_program_on_provenance(&pres,ledger,&[],Default::default()).unwrap();
    assert_eq!(before,vec![32,242,71,506]);
    assert_eq!(out.expansion.execution.glyphs,vec![549,442,506]);
    assert_eq!(ledger.ligature_trace_stats().unwrap().0,prior_events+1);
    let g=ledger.glyphs();
    assert_eq!(g[0].sources(),&[5]);assert!(g[0].ligature_lineage().is_none());
    assert_eq!(g[1].sources(),&[2,3,4]);
    let merged=g[1].ligature_lineage().unwrap();
    assert_eq!(merged.components(),&[vec![2,3],vec![4]]);assert!(merged.ambiguous());
    assert_eq!(gd.glyph_class(g[1].glyph_id),gd.glyph_class(442));
    assert_eq!(g[2].sources(),&[0,1]);
    let reph=g[2].ligature_lineage().unwrap();
    assert_eq!(reph.id(),1);assert!(!reph.ambiguous());
    assert_eq!(ordinary.expansion.execution.glyphs,out.expansion.execution.glyphs);
    let mut sources=ledger.glyphs().iter().flat_map(|g|g.sources().iter().copied()).collect::<Vec<_>>();
    sources.sort_unstable();assert_eq!(sources,(0..r.scalars().len()).collect::<Vec<_>>());
    assert!(ledger.ligature_trace_stats().is_some());
    let mut report=format!("INDIC_PRES_CONTINUE before={before:?} after={:?}\n",out.expansion.execution.glyphs);
    for g in ledger.glyphs(){
        report.push_str(&format!("INDIC_PRES_COMPONENT glyph={} class={:?} sources={:?} lineage={:?}\n",g.glyph_id,gd.glyph_class(g.glyph_id),g.sources(),g.ligature_lineage()));
    }
    let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/indic-pres-continuation.txt");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();std::fs::write(path,report).unwrap();
}

#[test]
fn continuation_rejects_mismatched_ledger_domain(){
    let (r,n)=source("र्त्ति");
    let f=parse_font(FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let b=face.table(*b"GSUB").unwrap();let layout=parse_gsub_layout(b,Default::default()).unwrap();
    let gd=parse_gdef_with_mark_set_limits(face.table(*b"GDEF").unwrap(),n,Default::default(),Default::default()).unwrap();
    let plan=build_gsub_base_plan(&layout,*b"dev2",None,&[*b"pres"],Default::default()).unwrap().unwrap();
    let program=compile_gsub_plan_program(b,&plan,n,Some(&gd),Default::default()).unwrap();
    let ledger=ProvenanceLedger::from_run(&r,n+1,Default::default()).unwrap();
    assert!(matches!(execute_gsub_program_on_provenance(&program,ledger,&[],Default::default()),Err(Error::Invalid("gsub continuation glyph domain"))));
}
