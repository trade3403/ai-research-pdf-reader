use rwcore::*;
const FONT:&[u8]=include_bytes!("fixtures/abeezee/ABeeZee-Regular.ttf");
fn fixture(kind:u16,sub:&[u16])->Vec<u8>{
    let mut w=vec![1,0,10,12,14,0,0,1,4,kind,0,1,8];w.extend_from_slice(sub);
    w.iter().flat_map(|v|v.to_be_bytes()).collect()
}
fn empty()->Vec<u8>{[1u16,0,10,12,14,0,0,0].iter().flat_map(|v|v.to_be_bytes()).collect()}
fn single(a:u16,z:u16)->Vec<u8>{fixture(1,&[2,8,1,z,1,1,a])}
fn multiple(a:u16)->Vec<u8>{fixture(2,&[1,8,1,14,1,1,a,2,11,12])}
fn ligature(a:u16,b:u16)->Vec<u8>{fixture(4,&[1,8,1,14,1,1,a,1,4,20,2,b])}
fn position(id:u16,delta:i16)->Vec<u8>{fixture(1,&[1,8,4,delta as u16,1,1,id])}
fn inputs(text:&str)->(SourceRun,FontMetrics<'static>,u32){
    let f=parse_font(FONT,Default::default()).unwrap();
    let face=f.face(0).unwrap();
    let metrics=parse_font_metrics(face,Default::default()).unwrap();
    let cmap=parse_unicode_cmap(face,Default::default()).unwrap();
    (map_source_run(text,&cmap,false,Default::default()).unwrap(),metrics,u32::from(cmap.glyph_count()))
}
fn run(s:&[u8],p:&[u8],input:&SourceRun,m:&FontMetrics<'_>,n:u32,flow:GposHorizontalFlow,l:JointShapeLimits)->Result<JointShapeResult,Error>{
    let sr=if s.len()==16{&[][..]}else{&[0u16][..]};
    let pr=if p.len()==16{&[][..]}else{&[0u16][..]};
    let gs=compile_gsub_program(s,sr,n,None,Default::default()).unwrap();
    let gp=compile_gpos_program(p,pr,n,None,Default::default()).unwrap();
    execute_joint_shape(&gs,&gp,input,m,&[],flow,l)
}
const LTR:GposHorizontalFlow=GposHorizontalFlow::LeftToRight;
const RTL:GposHorizontalFlow=GposHorizontalFlow::RightToLeft;
#[test]fn replacement_uses_new_metrics_and_positioning(){
    let (r,m,n)=inputs("AA");let a=r.glyphs()[0].glyph_id;
    let z=86;assert_ne!(a,z);
    let out=run(&single(a,z),&position(z,17),&r,&m,n,LTR,Default::default()).unwrap();
    assert_eq!(out.substitution.expansion.execution.glyphs,vec![z,z]);
    assert_eq!(out.design_advances,vec![(585,0);2]);
    assert_eq!(out.positioning.design_origins,vec![(0,0),(602,0)]);
    assert_eq!(out.positioning.adjustments[1].design.x_advance,17);
    assert_eq!(out.provenance.glyphs()[1].sources(),&[1]);
}
#[test]fn expansion_provenance_and_post_metrics(){
    let (r,m,n)=inputs("A");let a=r.glyphs()[0].glyph_id;
    let out=run(&multiple(a),&position(12,-9),&r,&m,n,LTR,Default::default()).unwrap();
    assert_eq!(out.substitution.expansion.execution.glyphs,vec![11,12]);
    assert_eq!(out.design_advances,vec![(i32::from(m.glyph(11).unwrap().advance_width),0),(i32::from(m.glyph(12).unwrap().advance_width),0)]);
    assert_eq!(out.provenance.glyphs()[0].sources(),&[0]);
    assert_eq!(out.provenance.glyphs()[1].sources(),&[0]);
    assert_eq!(out.positioning.adjustments[1].design.x_advance,-9);
}
#[test]fn contraction_provenance_and_rtl(){
    let (r,m,n)=inputs("ABAB");let a=r.glyphs()[0].glyph_id;let b=r.glyphs()[1].glyph_id;
    let out=run(&ligature(a,b),&position(20,10),&r,&m,n,RTL,Default::default()).unwrap();
    let w=i32::from(m.glyph(20).unwrap().advance_width)+10;
    assert_eq!(out.substitution.expansion.execution.glyphs,vec![20,20]);
    assert_eq!(out.provenance.glyphs()[0].sources(),&[0,1]);
    assert_eq!(out.provenance.glyphs()[1].sources(),&[2,3]);
    assert_eq!(out.positioning.design_origins,vec![(-w,0),(-2*w,0)]);
}
#[test]fn empty_roots_preserve_source(){
    let (r,m,n)=inputs("A");let out=run(&empty(),&empty(),&r,&m,n,LTR,Default::default()).unwrap();
    assert_eq!(out.design_advances,vec![(668,0)]);
    assert_eq!(out.provenance.glyphs()[0].sources(),&[0]);
    assert_eq!(out.positioning.adjustments,vec![GposRunAdjustment::default()]);
}
#[test]fn empty_text(){
    let (r,m,n)=inputs("");let out=run(&empty(),&empty(),&r,&m,n,LTR,Default::default()).unwrap();
    assert!(out.positioning.adjustments.is_empty());assert!(out.provenance.glyphs().is_empty());
}
#[test]fn domain_mismatch(){
    let (r,m,n)=inputs("A");let b=empty();
    let gs=compile_gsub_program(&b,&[],n,None,Default::default()).unwrap();
    let gp=compile_gpos_program(&b,&[],n-1,None,Default::default()).unwrap();
    assert!(matches!(execute_joint_shape(&gs,&gp,&r,&m,&[],LTR,Default::default()),Err(Error::Invalid(_))));
}
#[test]fn output_cap_rejects_expansion_atomically(){
    let (r,m,n)=inputs("A");let before=r.clone();
    let l=JointShapeLimits{max_output_glyphs:1,..Default::default()};
    assert!(matches!(run(&multiple(r.glyphs()[0].glyph_id),&empty(),&r,&m,n,LTR,l),Err(Error::Limit(_))));
    assert_eq!(r,before);
}
#[test]fn native_font_feature_pipeline(){
    let (r,m,n)=inputs("AVATAR");let font=parse_font(FONT,Default::default()).unwrap();let face=font.face(0).unwrap();
    let sb=face.table(*b"GSUB").unwrap();let pb=face.table(*b"GPOS").unwrap();
    let gd=face.table(*b"GDEF").map(|x|parse_gdef(x,n,Default::default()).unwrap());
    let sl=parse_gsub_layout(sb,Default::default()).unwrap();let pl=parse_gpos_layout(pb,Default::default()).unwrap();
    let sp=build_gsub_base_plan(&sl,*b"latn",None,&[*b"liga"],Default::default()).unwrap().unwrap();
    let pp=build_gpos_base_plan(&pl,*b"latn",None,&[*b"kern"],Default::default()).unwrap().unwrap();
    let gs=compile_gsub_plan_program(sb,&sp,n,gd.as_ref(),Default::default()).unwrap();
    let gp=compile_gpos_plan_program(pb,&pp,n,gd.as_ref(),Default::default()).unwrap();
    let out=execute_joint_shape(&gs,&gp,&r,&m,&[],LTR,Default::default()).unwrap();
    assert_eq!(out.positioning.adjustments.len(),out.provenance.glyphs().len());
    assert!(out.positioning.adjustments.iter().any(|a|a.design.x_advance!=0));
}

static FACE_KERN_TAGS:[[u8;4];1]=[*b"kern"];
static FACE_UNKNOWN_TAGS:[[u8;4];1]=[*b"ZZZZ"];
static FACE_KERN_UNKNOWN_TAGS:[[u8;4];2]=[*b"kern",*b"ZZZZ"];
fn face_options()->FaceShapeOptions<'static>{
    FaceShapeOptions{script:*b"latn",language:None,substitution_tags:&[],
        positioning_tags:&FACE_KERN_TAGS,alternates:&[],flow:LTR,
        allow_missing_glyphs:false,require_requested_features:true}
}
#[test]fn same_face_native_text_to_positioned_run(){
    let font=parse_font(FONT,Default::default()).unwrap();let face=font.face(0).unwrap();
    let out=shape_font_face(face,"AVATAR",face_options(),Default::default()).unwrap();
    assert_eq!(out.source.scalars().len(),6);
    assert_eq!(out.units_per_em,parse_font_metrics(face,Default::default()).unwrap().head().units_per_em);
    assert_eq!(out.positioning_plan.script,*b"latn");
    assert!(out.positioning_plan.unavailable_tags.is_empty());
    assert!(out.shaped.positioning.adjustments.iter().any(|a|a.design.x_advance!=0));
    let m=parse_font_metrics(face,Default::default()).unwrap();
    for (g,w) in out.shaped.provenance.glyphs().iter().zip(&out.shaped.design_advances){
        assert_eq!(*w,(i32::from(m.glyph(g.glyph_id).unwrap().advance_width),0));
    }
}
#[test]fn same_face_reports_unavailable_tags_or_rejects(){
    let font=parse_font(FONT,Default::default()).unwrap();let face=font.face(0).unwrap();
    let mut o=face_options();o.substitution_tags=&FACE_UNKNOWN_TAGS;o.positioning_tags=&FACE_KERN_UNKNOWN_TAGS;
    assert!(matches!(shape_font_face(face,"AV",o,Default::default()),Err(Error::Unsupported(_))));
    o.require_requested_features=false;
    let out=shape_font_face(face,"AV",o,Default::default()).unwrap();
    assert_eq!(out.substitution_plan.unavailable_tags,vec![*b"ZZZZ"]);
    assert_eq!(out.positioning_plan.unavailable_tags,vec![*b"ZZZZ"]);
}
#[test]fn same_face_missing_glyph_policy(){
    let font=parse_font(FONT,Default::default()).unwrap();let face=font.face(0).unwrap();
    let mut o=face_options();let text="A\u{10ffff}";
    assert!(matches!(shape_font_face(face,text,o,Default::default()),Err(Error::Invalid(_))));
    o.allow_missing_glyphs=true;
    let out=shape_font_face(face,text,o,Default::default()).unwrap();
    assert!(out.source.glyphs()[1].missing);
    assert_eq!(out.source.glyphs()[1].glyph_id,0);
    assert_eq!(out.source.byte_range(1,2).unwrap(),1..5);
}
#[test]fn same_face_early_source_and_tag_limits(){
    let font=parse_font(FONT,Default::default()).unwrap();let face=font.face(0).unwrap();
    let mut l=FaceShapeLimits::default();l.source.max_bytes=1;
    assert!(matches!(shape_font_face(face,"AV",face_options(),l),Err(Error::Limit(_))));
    let mut l=FaceShapeLimits::default();l.positioning_plan.max_requested_tags=0;
    assert!(matches!(shape_font_face(face,"A",face_options(),l),Err(Error::Limit(_))));
    let mut l=FaceShapeLimits::default();l.joint.max_output_glyphs=1;
    assert!(matches!(shape_font_face(face,"AV",face_options(),l),Err(Error::Limit(_))));
}
#[test]fn same_face_empty_text_and_empty_selection(){
    let font=parse_font(FONT,Default::default()).unwrap();let face=font.face(0).unwrap();
    let mut o=face_options();o.positioning_tags=&[];
    let out=shape_font_face(face,"",o,Default::default()).unwrap();
    assert!(out.source.glyphs().is_empty());
    assert!(out.shaped.positioning.adjustments.is_empty());
}
#[test]fn same_face_rtl_nominal_pen_without_optional_features(){
    let font=parse_font(FONT,Default::default()).unwrap();let face=font.face(0).unwrap();
    let mut o=face_options();o.positioning_tags=&[];o.flow=RTL;
    let out=shape_font_face(face,"AA",o,Default::default()).unwrap();
    let mut x=0;
    for ((w,a),origin) in out.shaped.design_advances.iter().zip(&out.shaped.positioning.adjustments).zip(&out.shaped.positioning.design_origins){
        x-=w.0+a.design.x_advance;assert_eq!(origin.0,x);
    }
}

// Two independent GSUB features, each one direct lookup: A -> 11 -> 12.
// Build actual ScriptList/FeatureList/LookupList bytes with two stages.
fn stage_fixture(a:u16)->Vec<u8>{
    let mut b=vec![0,1,0,0,0,0,0,0,0,0];
    fn w(b:&mut Vec<u8>,v:u16){b.extend(v.to_be_bytes());}
    fn set(b:&mut [u8],at:usize,v:usize){b[at..at+2].copy_from_slice(&(v as u16).to_be_bytes());}
    let at=b.len();set(&mut b,4,at);w(&mut b,1);b.extend(b"DFLT");w(&mut b,8);
    for v in [4,0,0,0xffff,2,0,1]{w(&mut b,v);}
    let at=b.len();set(&mut b,6,at);w(&mut b,2);
    for (tag,rel) in [(b"ccmp",14),(b"liga",20)]{b.extend(tag);w(&mut b,rel);}
    for v in [0,1,0,0,1,1]{w(&mut b,v);}
    let at=b.len();set(&mut b,8,at);for v in [2,6,28]{w(&mut b,v);}
    for (from,to) in [(a,11),(11,12)]{
        for v in [1,0,1,8,2,8,1,to,1,1,from]{w(&mut b,v);}
    }
    b
}
fn stage_program(b:&[u8],n:u32)->CompiledGsubProgram<'_>{
    let layout=parse_gsub_layout(b,Default::default()).unwrap();
    let p=build_gsub_base_plan(&layout,*b"DFLT",None,&[*b"ccmp",*b"liga"],Default::default()).unwrap().unwrap();
    compile_gsub_plan_program(b,&p,n,None,Default::default()).unwrap()
}
fn stages()->[ShapeStageSpec;2]{[ShapeStageSpec{features:vec![0]},ShapeStageSpec{features:vec![1]}]}
#[test]fn staged_joint_order_and_final_metrics(){
    let (r,m,n)=inputs("AA");let sb=stage_fixture(r.glyphs()[0].glyph_id);let gs=stage_program(&sb,n);
    let pb=position(12,17);let gp=compile_gpos_program(&pb,&[0],n,None,Default::default()).unwrap();
    let masks=ScalarFeatureMasks::build(gs.validated_plan().unwrap(),2,&[],Default::default()).unwrap();
    let x=execute_staged_joint_shape(&gs,&gp,&r,&m,&[],&masks,&stages(),LTR,Default::default(),Default::default(),None).unwrap();
    assert_eq!(x.shaped.substitution.expansion.execution.glyphs,vec![12,12]);
    assert_eq!(x.trace.iter().map(|t|t.changes).collect::<Vec<_>>(),vec![2,2]);
    assert_eq!(x.shaped.design_advances,vec![(i32::from(m.glyph(12).unwrap().advance_width),0);2]);
    assert!(x.shaped.positioning.adjustments.iter().all(|a|a.design.x_advance==17));
    let mut rev=stages();rev.reverse();
    let y=execute_staged_joint_shape(&gs,&gp,&r,&m,&[],&masks,&rev,LTR,Default::default(),Default::default(),None).unwrap();
    assert_eq!(y.shaped.substitution.expansion.execution.glyphs,vec![11,11]);
    assert!(y.shaped.positioning.adjustments.iter().all(|a|a.design.x_advance==0));
}
#[test]fn staged_joint_mask_range_and_gpos_namespace(){
    let (r,m,n)=inputs("AA");let sb=stage_fixture(r.glyphs()[0].glyph_id);let gs=stage_program(&sb,n);
    let pb=position(11,19);let gp=compile_gpos_program(&pb,&[0],n,None,Default::default()).unwrap();
    let masks=ScalarFeatureMasks::build(gs.validated_plan().unwrap(),2,
        &[FeatureMaskOverride{feature:1,start:1,end:2,enabled:false}],Default::default()).unwrap();
    let x=execute_staged_joint_shape(&gs,&gp,&r,&m,&[],&masks,&stages(),RTL,Default::default(),Default::default(),None).unwrap();
    assert_eq!(x.shaped.substitution.expansion.execution.glyphs,vec![12,11]);
    assert_eq!(x.glyph_masks,vec![3,1]);assert!(x.skipped_roots>0);
    assert_eq!(x.shaped.positioning.adjustments[1].design.x_advance,19);
    assert_eq!(x.shaped.provenance.glyphs()[1].sources(),&[1]);
}
#[test]fn staged_joint_limits_and_partition(){
    let (r,m,n)=inputs("AA");let sb=stage_fixture(r.glyphs()[0].glyph_id);let gs=stage_program(&sb,n);
    let pb=empty();let gp=compile_gpos_program(&pb,&[],n,None,Default::default()).unwrap();
    let masks=ScalarFeatureMasks::build(gs.validated_plan().unwrap(),2,&[],Default::default()).unwrap();
    let x=execute_staged_joint_shape(&gs,&gp,&r,&m,&[],&masks,&stages(),LTR,Default::default(),Default::default(),None).unwrap();
    let before=r.clone();
    assert!(matches!(execute_staged_joint_shape(&gs,&gp,&r,&m,&[],&masks,&stages(),LTR,Default::default(),
        JointStageLimits{max_mask_work:x.mask_work-1,..Default::default()},None),Err(Error::Limit(_))));
    assert!(matches!(execute_staged_joint_shape(&gs,&gp,&r,&m,&[],&masks,&stages()[..1],LTR,Default::default(),Default::default(),None),Err(Error::Invalid(_))));
    assert_eq!(r,before);
}
#[test]fn staged_joint_native_trace_opt_in(){
    let (r,m,n)=inputs("AVATAR");let f=parse_font(FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let sb=face.table(*b"GSUB").unwrap();let pb=face.table(*b"GPOS").unwrap();
    let gd=parse_gdef(face.table(*b"GDEF").unwrap(),n,Default::default()).unwrap();
    let sl=parse_gsub_layout(sb,Default::default()).unwrap();let pl=parse_gpos_layout(pb,Default::default()).unwrap();
    let sp=build_gsub_base_plan(&sl,*b"latn",None,&[*b"liga"],Default::default()).unwrap().unwrap();
    let pp=build_gpos_base_plan(&pl,*b"latn",None,&[*b"kern"],Default::default()).unwrap().unwrap();
    let gs=compile_gsub_plan_program(sb,&sp,n,Some(&gd),Default::default()).unwrap();
    let gp=compile_gpos_plan_program(pb,&pp,n,Some(&gd),Default::default()).unwrap();
    let specs=if sp.features.is_empty(){vec![]}else{vec![ShapeStageSpec{features:sp.features.clone()}]};
    let masks=ScalarFeatureMasks::build(&sp,r.scalars().len(),&[],Default::default()).unwrap();
    let x=execute_staged_joint_shape(&gs,&gp,&r,&m,&[],&masks,&specs,LTR,Default::default(),Default::default(),Some((&gd,Default::default()))).unwrap();
    let y=execute_joint_shape_with_ligatures(&gs,&gp,&r,&m,&gd,&[],LTR,Default::default(),Default::default()).unwrap();
    assert_eq!(x.shaped.positioning,y.positioning);
    assert_eq!(x.shaped.substitution,y.substitution);
    assert_eq!(x.shaped.provenance.ligature_trace_stats().unwrap().0,0);
    assert_eq!(x.trace.iter().map(|t|t.changes).sum::<usize>(),x.shaped.substitution.expansion.execution.changes);
}

fn dual_gpos_fixture(a:u16)->Vec<u8>{
    let mut b=vec![0,1,0,0,0,0,0,0,0,0];
    fn w(b:&mut Vec<u8>,v:u16){b.extend(v.to_be_bytes());}
    fn set(b:&mut [u8],at:usize,v:usize){b[at..at+2].copy_from_slice(&(v as u16).to_be_bytes());}
    let at=b.len();set(&mut b,4,at);w(&mut b,1);b.extend(b"DFLT");w(&mut b,8);
    for v in [4,0,0,0xffff,2,0,1]{w(&mut b,v);}
    let at=b.len();set(&mut b,6,at);w(&mut b,2);
    for (tag,rel) in [(b"kern",14),(b"mark",20)]{b.extend(tag);w(&mut b,rel);}
    for v in [0,1,0,0,1,1]{w(&mut b,v);}
    let at=b.len();set(&mut b,8,at);for v in [2,6,28]{w(&mut b,v);}
    for (id,delta) in [(a,7),(11,13)]{for v in [1,0,1,8,1,8,4,delta,1,1,id]{w(&mut b,v);}}
    b
}
fn dual_gp(b:&[u8],n:u32)->CompiledGposProgram<'_>{
    let l=parse_gpos_layout(b,Default::default()).unwrap();
    let p=build_gpos_base_plan(&l,*b"DFLT",None,&[*b"kern",*b"mark"],Default::default()).unwrap().unwrap();
    compile_gpos_plan_program(b,&p,n,None,Default::default()).unwrap()
}
fn dual_run(r:&SourceRun,m:&FontMetrics<'_>,n:u32,se:&[FeatureMaskOverride],pe:&[FeatureMaskOverride],
    ps:&[ShapeStageSpec],pl:JointStageLimits)->Result<DualStageShapeResult,Error>{
    let sb=stage_fixture(r.glyphs()[0].glyph_id);let gs=stage_program(&sb,n);
    let pb=dual_gpos_fixture(12);let gp=dual_gp(&pb,n);
    let sm=ScalarFeatureMasks::build(gs.validated_plan().unwrap(),r.scalars().len(),se,Default::default())?;
    let pm=GposScalarFeatureMasks::build(gp.validated_plan().unwrap(),r.scalars().len(),pe,Default::default())?;
    execute_dual_stage_joint_shape(&gs,&gp,r,m,&[],&sm,&stages(),LTR,Default::default(),Default::default(),
        None,JointPositionStages{masks:&pm,specs:ps,limits:pl})
}
fn dual_disable(feature:u16,start:usize,end:usize)->FeatureMaskOverride{
    FeatureMaskOverride{feature,start,end,enabled:false}
}
#[test]fn dual_stage_independent_masks_post_substitution(){
    let (r,m,n)=inputs("AAA");
    let x=dual_run(&r,&m,n,&[dual_disable(1,1,2)],&[dual_disable(0,2,3)],&stages(),Default::default()).unwrap();
    assert_eq!(x.staged.shaped.substitution.expansion.execution.glyphs,vec![12,11,12]);
    assert_eq!(x.staged.glyph_masks,vec![3,1,3]);
    assert_eq!(x.staged.shaped.positioning.adjustments.iter().map(|a|a.design.x_advance).collect::<Vec<_>>(),vec![7,13,0]);
    assert_eq!(x.positioning_schedule.root_count(),2);
    assert_eq!(x.staged.shaped.design_advances.iter().map(|p|p.0).collect::<Vec<_>>(),
        [12,11,12].iter().map(|id|i32::from(m.glyph(*id).unwrap().advance_width)).collect::<Vec<_>>());
}
#[test]fn dual_stage_position_budget_partition_and_atomicity(){
    let (r,m,n)=inputs("AA");let before=r.clone();
    assert!(matches!(dual_run(&r,&m,n,&[],&[],&stages()[..1],Default::default()),Err(Error::Invalid(_))));
    assert!(matches!(dual_run(&r,&m,n,&[],&[],&stages(),JointStageLimits{max_mask_work:3,..Default::default()}),Err(Error::Limit(_))));
    assert!(dual_run(&r,&m,n,&[],&[],&stages(),JointStageLimits{max_mask_work:4,..Default::default()}).is_ok());
    assert_eq!(r,before);
}
#[test]fn dual_stage_reordered_position_stages(){
    let (r,m,n)=inputs("AA");let mut ps=stages();ps.reverse();
    let x=dual_run(&r,&m,n,&[],&[],&ps,Default::default()).unwrap();
    assert_eq!(x.positioning_schedule.stages()[0].features(),&[1]);
    assert_eq!(x.staged.schedule.stages()[0].features(),&[0]);
    assert_eq!(x.staged.shaped.positioning.adjustments[0].design.x_advance,7);
}
fn face_stage_request(specs:&[ShapeStageSpec])->FaceStageRequest<'_>{
    FaceStageRequest{specs,overrides:&[],masks:Default::default(),stages:Default::default()}
}
#[test]fn dual_stage_same_face_native_strict_parity(){
    let f=parse_font(FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let o=face_options();let base=shape_font_face_with_ligatures(face,"AVATAR",o,Default::default(),Default::default()).unwrap();
    let ss=if base.substitution_plan.features.is_empty(){vec![]}else{vec![ShapeStageSpec{features:base.substitution_plan.features.clone()}]};
    let ps=vec![ShapeStageSpec{features:base.positioning_plan.features.clone()}];
    let x=shape_font_face_dual_stage(face,"AVATAR",o,Default::default(),face_stage_request(&ss),face_stage_request(&ps),Some(Default::default())).unwrap();
    assert_eq!(x.source,base.source);
    assert_eq!(x.shaped.staged.shaped.positioning,base.shaped.positioning);
    assert_eq!(x.shaped.staged.shaped.substitution,base.shaped.substitution);
    assert!(x.shaped.staged.shaped.positioning.adjustments.iter().any(|a|a.design.x_advance!=0));
    assert_eq!(x.shaped.staged.shaped.provenance.ligature_trace_stats().unwrap().0,0);
}
#[test]fn dual_stage_same_face_empty_plans(){
    let f=parse_font(FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let mut o=face_options();o.positioning_tags=&[];
    let base=shape_font_face(face,"",o,Default::default()).unwrap();
    let specs=|f:&[u16]|if f.is_empty(){vec![]}else{vec![ShapeStageSpec{features:f.to_vec()}]};
    let ss=specs(&base.substitution_plan.features);let ps=specs(&base.positioning_plan.features);
    let x=shape_font_face_dual_stage(face,"",o,Default::default(),face_stage_request(&ss),face_stage_request(&ps),None).unwrap();
    assert!(x.shaped.staged.shaped.positioning.adjustments.is_empty());
    assert!(x.shaped.staged.shaped.provenance.glyphs().is_empty());
}

// Explicit one-feature plan around the existing independently tested
// lookup fixtures. Feature indices deliberately coincide across tables.
fn dual_one_feature(tag:[u8;4],kind:u16,flag:u16,sub:&[u16])->Vec<u8>{
    let mut b=vec![0,1,0,0,0,0,0,0,0,0];
    fn w(b:&mut Vec<u8>,v:u16){b.extend(v.to_be_bytes());}
    fn set(b:&mut [u8],at:usize,v:usize){b[at..at+2].copy_from_slice(&(v as u16).to_be_bytes());}
    let at=b.len();set(&mut b,4,at);w(&mut b,1);b.extend(b"DFLT");w(&mut b,8);
    for v in [4,0,0,0xffff,1,0]{w(&mut b,v);}
    let at=b.len();set(&mut b,6,at);w(&mut b,1);b.extend(tag);w(&mut b,8);
    for v in [0,1,0]{w(&mut b,v);}
    let at=b.len();set(&mut b,8,at);
    for v in [1,4,kind,flag,1,8]{w(&mut b,v);}
    for &v in sub{w(&mut b,v);}
    b
}
fn dual_edit_run(sb:&[u8],pb:&[u8],r:&SourceRun,m:&FontMetrics<'_>,n:u32,
    se:&[FeatureMaskOverride],pe:&[FeatureMaskOverride],gd:Option<&Gdef>,
    flow:GposHorizontalFlow,limits:JointShapeLimits,projection:usize)->Result<DualStageShapeResult,Error>{
    let sl=parse_gsub_layout(sb,Default::default())?;
    let pl=parse_gpos_layout(pb,Default::default())?;
    let sp=build_gsub_base_plan(&sl,*b"DFLT",None,&[*b"liga"],Default::default())?.unwrap();
    let pp=build_gpos_base_plan(&pl,*b"DFLT",None,&[*b"kern"],Default::default())?.unwrap();
    let gs=compile_gsub_plan_program(sb,&sp,n,gd,Default::default())?;
    let gp=compile_gpos_plan_program(pb,&pp,n,gd,Default::default())?;
    let sm=ScalarFeatureMasks::build(&sp,r.scalars().len(),se,Default::default())?;
    let pm=GposScalarFeatureMasks::build(&pp,r.scalars().len(),pe,Default::default())?;
    let ss=[ShapeStageSpec{features:vec![0]}];
    execute_dual_stage_joint_shape(&gs,&gp,r,m,&[],&sm,&ss,flow,limits,Default::default(),
        gd.map(|g|(g,JointLigatureLimits::default())),JointPositionStages{
            masks:&pm,specs:&ss,limits:JointStageLimits{max_mask_work:projection,..Default::default()}})
}
#[test]fn dual_expansion_inherits_position_masks(){
    let (r,m,n)=inputs("AA");let a=r.glyphs()[0].glyph_id;
    let sb=dual_one_feature(*b"liga",2,0,&[1,8,1,14,1,1,a,2,11,12]);
    // Same advance adjustment for both descendants.
    let pb=dual_one_feature(*b"kern",1,0,&[1,8,4,9,1,2,11,12]);
    for flow in [LTR,RTL]{
        let x=dual_edit_run(&sb,&pb,&r,&m,n,&[],&[dual_disable(0,1,2)],None,flow,Default::default(),100).unwrap().staged.shaped;
        assert_eq!(x.substitution.expansion.execution.glyphs,vec![11,12,11,12]);
        assert_eq!(x.provenance.glyphs().iter().map(|g|g.sources()[0]).collect::<Vec<_>>(),vec![0,0,1,1]);
        assert_eq!(x.positioning.adjustments.iter().map(|a|a.design.x_advance).collect::<Vec<_>>(),vec![9,9,0,0]);
        assert_eq!(x.design_advances[1].0,i32::from(m.glyph(12).unwrap().advance_width));
    }
}
#[test]fn dual_contraction_intersects_position_masks(){
    let (r,m,n)=inputs("ABAB");let a=r.glyphs()[0].glyph_id;let b=r.glyphs()[1].glyph_id;
    let sb=dual_one_feature(*b"liga",4,0,&[1,8,1,14,1,1,a,1,4,20,2,b]);
    let pb=dual_one_feature(*b"kern",1,0,&[1,8,4,10,1,1,20]);
    for flow in [LTR,RTL]{
        let x=dual_edit_run(&sb,&pb,&r,&m,n,&[],&[dual_disable(0,1,2)],None,flow,Default::default(),100).unwrap().staged.shaped;
        assert_eq!(x.substitution.expansion.execution.glyphs,vec![20,20]);
        assert_eq!(x.provenance.glyphs()[0].sources(),&[0,1]);
        assert_eq!(x.provenance.glyphs()[1].sources(),&[2,3]);
        assert_eq!(x.positioning.adjustments.iter().map(|a|a.design.x_advance).collect::<Vec<_>>(),vec![0,10]);
        let w=i32::from(m.glyph(20).unwrap().advance_width);
        assert_eq!(x.positioning.design_origins,if flow==LTR{vec![(0,0),(w,0)]}else{vec![(-w,0),(-2*w-10,0)]});
    }
}
#[test]fn dual_contraction_strict_gsub_mask_independent(){
    let (r,m,n)=inputs("ABAB");let a=r.glyphs()[0].glyph_id;let b=r.glyphs()[1].glyph_id;
    let sb=dual_one_feature(*b"liga",4,0,&[1,8,1,14,1,1,a,1,4,20,2,b]);
    let pb=dual_one_feature(*b"kern",1,0,&[1,8,4,10,1,1,20]);
    let x=dual_edit_run(&sb,&pb,&r,&m,n,&[dual_disable(0,1,2)],&[],None,LTR,Default::default(),100).unwrap().staged;
    assert_eq!(x.shaped.substitution.expansion.execution.glyphs,vec![a,b,20]);
    assert_eq!(x.shaped.positioning.adjustments[2].design.x_advance,10);
    assert!(x.blocked_inputs>0);
}
#[test]fn dual_expansion_final_projection_and_output_caps(){
    let (r,m,n)=inputs("A");let a=r.glyphs()[0].glyph_id;let before=r.clone();
    let sb=dual_one_feature(*b"liga",2,0,&[1,8,1,14,1,1,a,2,11,12]);
    let pb=dual_one_feature(*b"kern",1,0,&[1,8,4,9,1,1,12]);
    assert!(matches!(dual_edit_run(&sb,&pb,&r,&m,n,&[],&[],None,LTR,Default::default(),3),Err(Error::Limit(_))));
    assert!(dual_edit_run(&sb,&pb,&r,&m,n,&[],&[],None,LTR,Default::default(),4).is_ok());
    assert!(matches!(dual_edit_run(&sb,&pb,&r,&m,n,&[],&[],None,LTR,
        JointShapeLimits{max_output_glyphs:1,..Default::default()},100),Err(Error::Limit(_))));
    assert_eq!(r,before);
}
#[test]fn dual_strict_component_anchors_and_masked_parent(){
    let (r,m,n)=inputs("ACBC");let a=r.glyphs()[0].glyph_id;let c=r.glyphs()[1].glyph_id;let b=r.glyphs()[2].glyph_id;
    let mut records=[(20u16,2u16),(c,3)];records.sort_unstable();
    let mut w=vec![1u16,0,12,0,0,0,2,2];for (g,k) in records{w.extend([g,g,k]);}
    let bytes:Vec<_>=w.iter().flat_map(|v|v.to_be_bytes()).collect();
    let gd=parse_gdef(&bytes,n,Default::default()).unwrap();
    let sb=dual_one_feature(*b"liga",4,LOOKUP_IGNORE_MARK,&[1,8,1,14,1,1,a,1,4,20,2,b]);
    let pb=dual_one_feature(*b"kern",5,0,&[1,12,18,1,24,36,1,1,c,1,1,20,1,0,6,1,10,20,
        1,4,2,6,12,1,100,200,1,300,400]);
    for flow in [LTR,RTL]{
        let x=dual_edit_run(&sb,&pb,&r,&m,n,&[],&[],Some(&gd),flow,Default::default(),100).unwrap().staged.shaped;
        assert_eq!(x.substitution.expansion.execution.glyphs,vec![20,c,c]);
        assert_eq!(x.provenance.glyphs()[0].ligature_lineage().unwrap().components(),&[vec![0],vec![2]]);
        for (i,delta) in [(1,(90,180)),(2,(290,380))]{
            let edge=x.positioning.edges[i].unwrap();assert_eq!(edge.parent,0);assert_eq!(edge.design_delta,delta);
            let o=x.positioning.design_origins[i];let adj=x.positioning.adjustments[i].design;
            assert_eq!((o.0+adj.x_placement,o.1+adj.y_placement),
                (x.positioning.design_origins[0].0+delta.0,x.positioning.design_origins[0].1+delta.1));
        }
        let y=dual_edit_run(&sb,&pb,&r,&m,n,&[],&[dual_disable(0,2,3)],Some(&gd),flow,Default::default(),100).unwrap().staged.shaped;
        assert!(y.positioning.edges.iter().all(Option::is_none));
    }
}

const INDIC_FONT:&[u8]=include_bytes!("fixtures/notosansdevanagari/NotoSansDevanagari[wdth,wght].ttf");
fn indic_inputs(text:&str)->(SourceRun,FontMetrics<'static>,u32){
    let f=parse_font(INDIC_FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let cmap=parse_unicode_cmap(face,Default::default()).unwrap();
    (map_source_run(text,&cmap,false,Default::default()).unwrap(),parse_font_metrics(face,Default::default()).unwrap(),u32::from(cmap.glyph_count()))
}
fn indic_edit_run(sb:&[u8],pb:&[u8],text:&str,r:&SourceRun,m:&FontMetrics<'_>,n:u32,
    se:&[FeatureMaskOverride],pe:&[FeatureMaskOverride],flow:GposHorizontalFlow,
    stages:JointStageLimits,position_work:usize,reorder:IndicGlyphReorderLimits)->Result<IndicJointShapeResult,Error>{
    let sl=parse_gsub_layout(sb,Default::default())?;let pl=parse_gpos_layout(pb,Default::default())?;
    let sp=build_gsub_base_plan(&sl,*b"DFLT",None,&[*b"liga"],Default::default())?.unwrap();
    let pp=build_gpos_base_plan(&pl,*b"DFLT",None,&[*b"kern"],Default::default())?.unwrap();
    let gs=compile_gsub_plan_program(sb,&sp,n,None,Default::default())?;
    let gp=compile_gpos_plan_program(pb,&pp,n,None,Default::default())?;
    let sm=ScalarFeatureMasks::build(&sp,r.scalars().len(),se,Default::default())?;
    let pm=GposScalarFeatureMasks::build(&pp,r.scalars().len(),pe,Default::default())?;
    let ss=[ShapeStageSpec{features:vec![0]}];
    execute_indic_joint_shape(&gs,&gp,r,m,&[],&sm,&ss,flow,Default::default(),stages,None,
        JointPositionStages{masks:&pm,specs:&ss,limits:JointStageLimits{max_mask_work:position_work,..Default::default()}},
        IndicJointRequest{text,properties:&bundled_indic_properties()?,scripts:&bundled_script_properties()?,reorder})
}
#[test]fn indic_joint_expansion_reorder_final_metrics_and_masks(){
    let t="कि";let (r,m,n)=indic_inputs(t);let a=r.glyphs()[0].glyph_id;let matra=r.glyphs()[1].glyph_id;
    let sb=dual_one_feature(*b"liga",2,0,&[1,8,1,14,1,1,matra,2,11,12]);
    let pb=dual_one_feature(*b"kern",1,0,&[1,8,4,9,1,2,11,12]);
    for flow in [LTR,RTL]{
        let x=indic_edit_run(&sb,&pb,t,&r,&m,n,&[dual_disable(0,0,1)],&[],flow,Default::default(),100,Default::default()).unwrap();
        let out=&x.shaped.staged.shaped;
        assert_eq!(x.logical_glyphs,vec![a,11,12]);
        assert_eq!(x.reorder.order,vec![1,2,0]);assert_eq!(x.reorder.inverse,vec![2,0,1]);
        assert_eq!(out.substitution.expansion.execution.glyphs,vec![11,12,a]);
        assert_eq!(x.shaped.staged.glyph_masks,vec![1,1,0]);
        assert_eq!(out.provenance.glyphs().iter().map(|g|g.sources()[0]).collect::<Vec<_>>(),vec![1,1,0]);
        let widths=[11,12,a].map(|id|i32::from(m.glyph(id).unwrap().advance_width));
        assert_eq!(out.design_advances,widths.map(|w|(w,0)).to_vec());
        assert_eq!(out.positioning.adjustments.iter().map(|a|a.design.x_advance).collect::<Vec<_>>(),
            vec![9,9,if a==11||a==12{9}else{0}]);
        let mut pen=0;
        for ((w,adj),origin) in out.design_advances.iter().zip(&out.positioning.adjustments).zip(&out.positioning.design_origins){
            let advance=w.0+adj.design.x_advance;if flow==RTL{pen-=advance;}assert_eq!(*origin,(pen,0));if flow==LTR{pen+=advance;}
        }
        let y=indic_edit_run(&sb,&pb,t,&r,&m,n,&[dual_disable(0,0,1)],&[dual_disable(0,1,2)],flow,Default::default(),100,Default::default()).unwrap();
        assert_eq!(y.shaped.staged.shaped.positioning.adjustments[0].design.x_advance,0);
        assert_eq!(y.shaped.staged.shaped.positioning.adjustments[1].design.x_advance,0);
        assert_eq!(y.shaped.staged.shaped.substitution,out.substitution);
    }
}
#[test]fn indic_joint_contracted_base_retains_sources(){
    let t="क़ि";let (r,m,n)=indic_inputs(t);let a=r.glyphs()[0].glyph_id;let b=r.glyphs()[1].glyph_id;let matra=r.glyphs()[2].glyph_id;
    let sb=dual_one_feature(*b"liga",4,0,&[1,8,1,14,1,1,a,1,4,20,2,b]);
    let pb=dual_one_feature(*b"kern",1,0,&[1,8,4,10,1,1,20]);
    let x=indic_edit_run(&sb,&pb,t,&r,&m,n,&[],&[dual_disable(0,1,2)],LTR,Default::default(),100,Default::default()).unwrap();
    assert_eq!(x.logical_glyphs,vec![20,matra]);assert_eq!(x.reorder.order,vec![1,0]);
    let out=&x.shaped.staged.shaped;
    assert_eq!(out.substitution.expansion.execution.glyphs,vec![matra,20]);
    assert_eq!(out.provenance.glyphs()[1].sources(),&[0,1]);
    assert_eq!(out.positioning.adjustments[1].design.x_advance,0);
    let y=indic_edit_run(&sb,&pb,t,&r,&m,n,&[],&[],LTR,Default::default(),100,Default::default()).unwrap();
    assert_eq!(y.shaped.staged.shaped.positioning.adjustments[1].design.x_advance,10);
}
#[test]fn indic_joint_reject_mixed_and_deferred(){
    let t="कि";let (r,m,n)=indic_inputs(t);let a=r.glyphs()[0].glyph_id;let b=r.glyphs()[1].glyph_id;
    let sb=dual_one_feature(*b"liga",4,0,&[1,8,1,14,1,1,a,1,4,20,2,b]);
    let pb=dual_one_feature(*b"kern",1,0,&[1,8,4,10,1,1,20]);
    let before=r.clone();
    assert!(matches!(indic_edit_run(&sb,&pb,t,&r,&m,n,&[],&[],LTR,Default::default(),100,Default::default()),Err(Error::Unsupported(_))));
    assert_eq!(r,before);
    let (r,m,n)=indic_inputs("क्षि");
    assert!(matches!(indic_edit_run(&sb,&pb,"क्षि",&r,&m,n,&[],&[],LTR,Default::default(),100,Default::default()),Err(Error::Unsupported(_))));
}
#[test]fn indic_joint_projection_and_reorder_budgets(){
    let t="कि";let (r,m,n)=indic_inputs(t);let a=r.glyphs()[0].glyph_id;let b=r.glyphs()[1].glyph_id;
    let sb=dual_one_feature(*b"liga",2,0,&[1,8,1,14,1,1,b,2,11,12]);
    let pb=dual_one_feature(*b"kern",1,0,&[1,8,4,9,1,1,a]);
    let x=indic_edit_run(&sb,&pb,t,&r,&m,n,&[],&[],LTR,Default::default(),100,Default::default()).unwrap();
    let work=x.shaped.staged.mask_work;
    assert!(matches!(indic_edit_run(&sb,&pb,t,&r,&m,n,&[],&[],LTR,JointStageLimits{max_mask_work:work-1,..Default::default()},100,Default::default()),Err(Error::Limit(_))));
    assert!(matches!(indic_edit_run(&sb,&pb,t,&r,&m,n,&[],&[],LTR,Default::default(),5,Default::default()),Err(Error::Limit(_))));
    assert!(matches!(indic_edit_run(&sb,&pb,t,&r,&m,n,&[],&[],LTR,Default::default(),100,
        IndicGlyphReorderLimits{max_glyphs:2,..Default::default()}),Err(Error::Limit(_))));
}
#[test]fn indic_same_face_dev2_native_nukt_selection(){
    let f=parse_font(INDIC_FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let sl=parse_gsub_layout(face.table(*b"GSUB").unwrap(),Default::default()).unwrap();
    let pl=parse_gpos_layout(face.table(*b"GPOS").unwrap(),Default::default()).unwrap();
    let tags=[*b"nukt"];let sp=build_gsub_base_plan(&sl,*b"dev2",None,&tags,Default::default()).unwrap().unwrap();
    let pp=build_gpos_base_plan(&pl,*b"dev2",None,&[],Default::default()).unwrap().unwrap();
    assert_eq!(sp.script,*b"dev2");assert!(sp.unavailable_tags.is_empty()&&!sp.lookups.is_empty());
    let ss=if sp.features.is_empty(){vec![]}else{vec![ShapeStageSpec{features:sp.features.clone()}]};
    let ps=if pp.features.is_empty(){vec![]}else{vec![ShapeStageSpec{features:pp.features.clone()}]};
    let req=|specs|FaceStageRequest{specs,overrides:&[],masks:Default::default(),stages:Default::default()};
    let t="क़ि";let o=FaceShapeOptions{script:*b"dev2",language:None,substitution_tags:&tags,
        positioning_tags:&[],alternates:&[],flow:LTR,allow_missing_glyphs:false,require_requested_features:true};
    let properties=bundled_indic_properties().unwrap();let scripts=bundled_script_properties().unwrap();
    let x=shape_font_face_indic_simple(face,o,Default::default(),req(&ss),req(&ps),None,
        IndicJointRequest{text:t,properties:&properties,scripts:&scripts,reorder:Default::default()}).unwrap();
    let baseline=shape_font_face(face,t,o,Default::default()).unwrap();
    assert_eq!(x.shaped.logical_glyphs,baseline.shaped.substitution.expansion.execution.glyphs);
    let out=&x.shaped.shaped.staged.shaped;
    let expected:Vec<_>=baseline.shaped.provenance.glyphs().iter().filter(|g|g.sources()==&[2])
        .chain(baseline.shaped.provenance.glyphs().iter().filter(|g|g.sources()!=&[2])).cloned().collect();
    assert_eq!(out.provenance.glyphs(),expected.as_slice());
    assert_eq!(out.provenance.glyphs()[0].sources(),&[2]);
    let metrics=parse_font_metrics(face,Default::default()).unwrap();
    for (g,w) in out.provenance.glyphs().iter().zip(&out.design_advances){
        assert_eq!(*w,(i32::from(metrics.glyph(g.glyph_id).unwrap().advance_width),0));
    }
}


#[test]fn reph_joint_native_after_base_metrics_and_provenance(){
    let f=parse_font(INDIC_FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let properties=bundled_indic_properties().unwrap();let scripts=bundled_script_properties().unwrap();
    let pl=parse_gpos_layout(face.table(*b"GPOS").unwrap(),Default::default()).unwrap();
    let pp=build_gpos_base_plan(&pl,*b"dev2",None,&[],Default::default()).unwrap().unwrap();
    let ps=if pp.features.is_empty(){vec![]}else{vec![ShapeStageSpec{features:pp.features.clone()}]};
    let position=FaceStageRequest{specs:&ps,overrides:&[],masks:Default::default(),stages:Default::default()};
    let metrics=parse_font_metrics(face,Default::default()).unwrap();
    for flow in [LTR,RTL]{
        let o=FaceShapeOptions{script:*b"dev2",language:None,substitution_tags:&[*b"rphf"],
            positioning_tags:&[],alternates:&[],flow,allow_missing_glyphs:false,require_requested_features:true};
        let x=shape_font_face_isolated_reph_after_base(face,o,Default::default(),position,
            IndicJointRequest{text:"र्क",properties:&properties,scripts:&scripts,reorder:Default::default()},
            Default::default()).unwrap().shaped;
        assert_eq!(x.logical_glyphs,vec![506,56]);
        assert_eq!(x.placement.order,vec![1,0]);
        assert_eq!(x.shaped.substitution.expansion.execution.glyphs,vec![56,506]);
        assert_eq!(x.glyph_masks,vec![0,1]);
        assert_eq!(x.shaped.provenance.glyphs()[0].sources(),&[2]);
        assert_eq!(x.shaped.provenance.glyphs()[1].sources(),&[0,1]);
        for (g,w) in x.shaped.provenance.glyphs().iter().zip(&x.shaped.design_advances){
            assert_eq!(*w,(i32::from(metrics.glyph(g.glyph_id).unwrap().advance_width),0));
        }
        assert!(matches!(shape_font_face_isolated_reph_after_base(face,o,Default::default(),position,
            IndicJointRequest{text:"र्कि",properties:&properties,scripts:&scripts,reorder:Default::default()},
            Default::default()),Err(Error::Unsupported(_))));
    }
}


// Synthetic positioning oracle over the retained font's nominal glyphs.
// The GSUB fixture deliberately contracts only the RA/virama prefix.
fn reph_joint_oracle(t:&str,pe:&[FeatureMaskOverride],flow:GposHorizontalFlow,
    limits:JointShapeLimits,probe:IndicProbeLimits,position_work:usize)->Result<RephJointShapeResult,Error>{
    let (r,m,n)=indic_inputs(t);
    let a=r.glyphs()[0].glyph_id;let h=r.glyphs()[1].glyph_id;
    let mut sb=dual_one_feature(*b"rphf",4,0,&[1,8,1,14,1,1,a,1,4,20,2,h]);
    // Replace the fixture's sole script tag; the other table is independent.
    sb[12..16].copy_from_slice(b"dev2");
    let pb=dual_one_feature(*b"kern",1,0,&[1,8,4,10,1,1,20]);
    let sl=parse_gsub_layout(&sb,Default::default())?;
    let pl=parse_gpos_layout(&pb,Default::default())?;
    let sp=build_gsub_base_plan(&sl,*b"dev2",None,&[*b"rphf"],Default::default())?.unwrap();
    let pp=build_gpos_base_plan(&pl,*b"DFLT",None,&[*b"kern"],Default::default())?.unwrap();
    let gs=compile_gsub_plan_program(&sb,&sp,n,None,Default::default())?;
    let gp=compile_gpos_plan_program(&pb,&pp,n,None,Default::default())?;
    let pm=GposScalarFeatureMasks::build(&pp,r.scalars().len(),pe,Default::default())?;
    let ps=[ShapeStageSpec{features:vec![0]}];
    execute_isolated_reph_joint(&sl,&gs,&gp,&r,&m,
        IndicJointRequest{text:t,properties:&bundled_indic_properties()?,scripts:&bundled_script_properties()?,reorder:Default::default()},
        flow,limits,probe,JointPositionStages{masks:&pm,specs:&ps,
            limits:JointStageLimits{max_mask_work:position_work,..Default::default()}})
}
#[test]fn reph_joint_position_mask_oracle_both_flows(){
    let t="र्क";let (r,m,_)=indic_inputs(t);let base=r.glyphs()[2].glyph_id;
    assert_ne!(base,20);
    for flow in [LTR,RTL]{
        for (overrides,delta) in [(vec![],10),(vec![dual_disable(0,0,1)],0),
            (vec![dual_disable(0,1,2)],0),(vec![dual_disable(0,2,3)],10)]{
            let x=reph_joint_oracle(t,&overrides,flow,Default::default(),Default::default(),100).unwrap();
            assert_eq!(x.logical_glyphs,vec![20,base]);
            assert_eq!(x.glyph_masks,vec![0,1]);
            let out=x.shaped;
            assert_eq!(out.substitution.expansion.execution.glyphs,vec![base,20]);
            assert_eq!(out.provenance.glyphs()[0].sources(),&[2]);
            assert_eq!(out.provenance.glyphs()[1].sources(),&[0,1]);
            assert_eq!(out.positioning.adjustments.iter().map(|a|a.design.x_advance).collect::<Vec<_>>(),vec![0,delta]);
            let b=i32::from(m.glyph(base).unwrap().advance_width);
            let w=i32::from(m.glyph(20).unwrap().advance_width);
            assert_eq!(out.design_advances,vec![(b,0),(w,0)]);
            assert_eq!(out.positioning.design_origins,if flow==LTR{vec![(0,0),(b,0)]}else{vec![(-b,0),(-b-w-delta,0)]});
        }
    }
}
#[test]fn reph_joint_resource_gates(){
    let t="र्क";
    assert!(matches!(reph_joint_oracle(t,&[],LTR,JointShapeLimits{max_output_glyphs:2,..Default::default()},
        Default::default(),100),Err(Error::Limit(_))));
    assert!(matches!(reph_joint_oracle(t,&[],LTR,Default::default(),
        IndicProbeLimits{max_evidence_work:0,..Default::default()},100),Err(Error::Limit(_))));
    assert!(matches!(reph_joint_oracle(t,&[],LTR,Default::default(),
        IndicProbeLimits{stages:JointStageLimits{max_mask_work:0,..Default::default()},..Default::default()},100),Err(Error::Limit(_))));
    assert!(matches!(reph_joint_oracle(t,&[],LTR,Default::default(),Default::default(),4),Err(Error::Limit(_))));
    assert!(reph_joint_oracle(t,&[],LTR,Default::default(),Default::default(),100).is_ok());
}


#[test]fn half_joint_native_contraction_metrics(){
    let f=parse_font(INDIC_FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let properties=bundled_indic_properties().unwrap();let scripts=bundled_script_properties().unwrap();
    let pl=parse_gpos_layout(face.table(*b"GPOS").unwrap(),Default::default()).unwrap();
    let pp=build_gpos_base_plan(&pl,*b"dev2",None,&[],Default::default()).unwrap().unwrap();
    let ps=if pp.features.is_empty(){vec![]}else{vec![ShapeStageSpec{features:pp.features.clone()}]};
    let position=FaceStageRequest{specs:&ps,overrides:&[],masks:Default::default(),stages:Default::default()};
    let metrics=parse_font_metrics(face,Default::default()).unwrap();
    for flow in [LTR,RTL]{
        let o=FaceShapeOptions{script:*b"dev2",language:None,substitution_tags:&[*b"half"],
            positioning_tags:&[],alternates:&[],flow,allow_missing_glyphs:false,require_requested_features:true};
        let x=shape_font_face_isolated_half(face,o,Default::default(),position,
            IndicJointRequest{text:"क्त",properties:&properties,scripts:&scripts,reorder:Default::default()},
            Default::default()).unwrap().shaped;
        assert_eq!(x.substitution.expansion.execution.glyphs,vec![232,71]);
        assert_eq!(x.provenance.glyphs()[0].sources(),&[0,1]);
        assert_eq!(x.provenance.glyphs()[1].sources(),&[2]);
        for (g,w) in x.provenance.glyphs().iter().zip(&x.design_advances){
            assert_eq!(*w,(i32::from(metrics.glyph(g.glyph_id).unwrap().advance_width),0));
        }
        assert!(matches!(shape_font_face_isolated_half(face,o,Default::default(),position,
            IndicJointRequest{text:"क्ति",properties:&properties,scripts:&scripts,reorder:Default::default()},
            Default::default()),Err(Error::Unsupported(_))));
    }
}


fn half_joint_oracle(pe:&[FeatureMaskOverride],flow:GposHorizontalFlow,
    limits:JointShapeLimits,probe:IndicProbeLimits,position_work:usize)->Result<JointShapeResult,Error>{
    let t="क्त";let (r,m,n)=indic_inputs(t);
    let a=r.glyphs()[0].glyph_id;let h=r.glyphs()[1].glyph_id;
    let mut sb=dual_one_feature(*b"half",4,0,&[1,8,1,14,1,1,a,1,4,20,2,h]);
    sb[12..16].copy_from_slice(b"dev2");
    let pb=dual_one_feature(*b"kern",1,0,&[1,8,4,10,1,1,20]);
    let sl=parse_gsub_layout(&sb,Default::default())?;
    let pl=parse_gpos_layout(&pb,Default::default())?;
    let sp=build_gsub_base_plan(&sl,*b"dev2",None,&[*b"half"],Default::default())?.unwrap();
    let pp=build_gpos_base_plan(&pl,*b"DFLT",None,&[*b"kern"],Default::default())?.unwrap();
    let gs=compile_gsub_plan_program(&sb,&sp,n,None,Default::default())?;
    let gp=compile_gpos_plan_program(&pb,&pp,n,None,Default::default())?;
    let pm=GposScalarFeatureMasks::build(&pp,r.scalars().len(),pe,Default::default())?;
    let ps=[ShapeStageSpec{features:vec![0]}];
    execute_isolated_half_joint(&sl,&gs,&gp,&r,&m,
        IndicJointRequest{text:t,properties:&bundled_indic_properties()?,scripts:&bundled_script_properties()?,reorder:Default::default()},
        flow,limits,probe,JointPositionStages{masks:&pm,specs:&ps,
            limits:JointStageLimits{max_mask_work:position_work,..Default::default()}})
}
#[test]fn half_joint_position_mask_oracle_both_flows(){
    let (r,m,_)=indic_inputs("क्त");let base=r.glyphs()[2].glyph_id;
    assert_ne!(base,20);
    for flow in [LTR,RTL]{
        for (overrides,delta) in [(vec![],10),(vec![dual_disable(0,0,1)],0),
            (vec![dual_disable(0,1,2)],0),(vec![dual_disable(0,2,3)],10)]{
            let out=half_joint_oracle(&overrides,flow,Default::default(),Default::default(),100).unwrap();
            assert_eq!(out.substitution.expansion.execution.glyphs,vec![20,base]);
            assert_eq!(out.provenance.glyphs()[0].sources(),&[0,1]);
            assert_eq!(out.provenance.glyphs()[1].sources(),&[2]);
            assert_eq!(out.positioning.adjustments.iter().map(|a|a.design.x_advance).collect::<Vec<_>>(),vec![delta,0]);
            let b=i32::from(m.glyph(base).unwrap().advance_width);
            let w=i32::from(m.glyph(20).unwrap().advance_width);
            assert_eq!(out.design_advances,vec![(w,0),(b,0)]);
            assert_eq!(out.positioning.design_origins,if flow==LTR{vec![(0,0),(w+delta,0)]}else{vec![(-w-delta,0),(-w-delta-b,0)]});
        }
    }
}
#[test]fn half_joint_resource_gates(){
    assert!(matches!(half_joint_oracle(&[],LTR,JointShapeLimits{max_output_glyphs:2,..Default::default()},
        Default::default(),100),Err(Error::Limit(_))));
    assert!(matches!(half_joint_oracle(&[],LTR,Default::default(),
        IndicProbeLimits{max_evidence_work:0,..Default::default()},100),Err(Error::Limit(_))));
    assert!(matches!(half_joint_oracle(&[],LTR,Default::default(),
        IndicProbeLimits{stages:JointStageLimits{max_mask_work:0,..Default::default()},..Default::default()},100),Err(Error::Limit(_))));
    assert!(matches!(half_joint_oracle(&[],LTR,Default::default(),Default::default(),4),Err(Error::Limit(_))));
    assert!(half_joint_oracle(&[],LTR,Default::default(),Default::default(),100).is_ok());
}


#[test]fn half_chain_joint_synthetic_position_oracle(){
    let t="क्क्त";let (r,m,n)=indic_inputs(t);
    let a=r.glyphs()[0].glyph_id;let h=r.glyphs()[1].glyph_id;let base=r.glyphs()[4].glyph_id;
    assert_ne!(base,20);
    let mut sb=dual_one_feature(*b"half",4,0,&[1,8,1,14,1,1,a,1,4,20,2,h]);
    sb[12..16].copy_from_slice(b"dev2");
    let pb=dual_one_feature(*b"kern",1,0,&[1,8,4,10,1,1,20]);
    let sl=parse_gsub_layout(&sb,Default::default()).unwrap();
    let pl=parse_gpos_layout(&pb,Default::default()).unwrap();
    let sp=build_gsub_base_plan(&sl,*b"dev2",None,&[*b"half"],Default::default()).unwrap().unwrap();
    let pp=build_gpos_base_plan(&pl,*b"DFLT",None,&[*b"kern"],Default::default()).unwrap().unwrap();
    let gs=compile_gsub_plan_program(&sb,&sp,n,None,Default::default()).unwrap();
    let gp=compile_gpos_plan_program(&pb,&pp,n,None,Default::default()).unwrap();
    let ps=[ShapeStageSpec{features:vec![0]}];
    let properties=bundled_indic_properties().unwrap();let scripts=bundled_script_properties().unwrap();
    for flow in [LTR,RTL]{
        for (overrides,delta) in [(vec![],[10,10]),(vec![dual_disable(0,1,2)],[0,10]),
            (vec![dual_disable(0,2,3)],[10,0]),(vec![dual_disable(0,4,5)],[10,10])]{
            let pm=GposScalarFeatureMasks::build(&pp,5,&overrides,Default::default()).unwrap();
            let out=execute_half_chain_joint(&sl,&gs,&gp,&r,&m,
                IndicJointRequest{text:t,properties:&properties,scripts:&scripts,reorder:Default::default()},
                flow,Default::default(),Default::default(),
                JointPositionStages{masks:&pm,specs:&ps,limits:Default::default()}).unwrap();
            assert_eq!(out.substitution.expansion.execution.glyphs,vec![20,20,base]);
            assert_eq!(out.provenance.glyphs()[0].sources(),&[0,1]);
            assert_eq!(out.provenance.glyphs()[1].sources(),&[2,3]);
            assert_eq!(out.provenance.glyphs()[2].sources(),&[4]);
            assert_eq!(out.positioning.adjustments.iter().map(|a|a.design.x_advance).collect::<Vec<_>>(),vec![delta[0],delta[1],0]);
            let w=i32::from(m.glyph(20).unwrap().advance_width);
            let b=i32::from(m.glyph(base).unwrap().advance_width);
            let x=w+delta[0];let y=w+delta[1];
            assert_eq!(out.design_advances,vec![(w,0),(w,0),(b,0)]);
            assert_eq!(out.positioning.design_origins,if flow==LTR{vec![(0,0),(x,0),(x+y,0)]}
                else{vec![(-x,0),(-x-y,0),(-x-y-b,0)]});
        }
    }
}
#[test]fn half_chain_native_scope_and_metrics(){
    let f=parse_font(INDIC_FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let properties=bundled_indic_properties().unwrap();let scripts=bundled_script_properties().unwrap();
    let pl=parse_gpos_layout(face.table(*b"GPOS").unwrap(),Default::default()).unwrap();
    let pp=build_gpos_base_plan(&pl,*b"dev2",None,&[],Default::default()).unwrap().unwrap();
    let ps=if pp.features.is_empty(){vec![]}else{vec![ShapeStageSpec{features:pp.features.clone()}]};
    let position=FaceStageRequest{specs:&ps,overrides:&[],masks:Default::default(),stages:Default::default()};
    let metrics=parse_font_metrics(face,Default::default()).unwrap();
    let mut report=String::new();
    for t in ["क्क्त","क्त्त","स्क्त","स्त्त"]{
        let o=FaceShapeOptions{script:*b"dev2",language:None,substitution_tags:&[*b"half"],
            positioning_tags:&[],alternates:&[],flow:LTR,allow_missing_glyphs:false,require_requested_features:true};
        let run=|flow|shape_font_face_half_chain(face,FaceShapeOptions{flow,..o},Default::default(),position,
            IndicJointRequest{text:t,properties:&properties,scripts:&scripts,reorder:Default::default()},Default::default());
        match run(LTR){
            Ok(x)=>{
                let y=run(RTL).unwrap();
                let ids=&x.shaped.substitution.expansion.execution.glyphs;
                assert_eq!(ids.len(),3);assert_eq!(ids,&y.shaped.substitution.expansion.execution.glyphs);
                for z in [&x.shaped,&y.shaped]{
                    assert_eq!(z.provenance.glyphs()[0].sources(),&[0,1]);
                    assert_eq!(z.provenance.glyphs()[1].sources(),&[2,3]);
                    assert_eq!(z.provenance.glyphs()[2].sources(),&[4]);
                    for (g,w) in z.provenance.glyphs().iter().zip(&z.design_advances){
                        assert_eq!(*w,(i32::from(metrics.glyph(g.glyph_id).unwrap().advance_width),0));
                    }
                }
                report.push_str(&format!("HALF_CHAIN_NATIVE {t} admitted ids={ids:?}\n"));
            }
            Err(Error::Unsupported(reason))=>report.push_str(&format!("HALF_CHAIN_NATIVE {t} excluded {reason}\n")),
            Err(e)=>panic!("unexpected Half chain error: {e:?}"),
        }
    }
    let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/half-chain-native.txt");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();std::fs::write(path,report).unwrap();
}


#[test]fn half_chain_joint_resource_and_scope_gates(){
    let t="क्क्त";let (r,m,n)=indic_inputs(t);let before=r.clone();
    let a=r.glyphs()[0].glyph_id;let h=r.glyphs()[1].glyph_id;
    let mut sb=dual_one_feature(*b"half",4,0,&[1,8,1,14,1,1,a,1,4,20,2,h]);
    sb[12..16].copy_from_slice(b"dev2");
    let pb=dual_one_feature(*b"kern",1,0,&[1,8,4,10,1,1,20]);
    let sl=parse_gsub_layout(&sb,Default::default()).unwrap();
    let pl=parse_gpos_layout(&pb,Default::default()).unwrap();
    let sp=build_gsub_base_plan(&sl,*b"dev2",None,&[*b"half"],Default::default()).unwrap().unwrap();
    let pp=build_gpos_base_plan(&pl,*b"DFLT",None,&[*b"kern"],Default::default()).unwrap().unwrap();
    let gs=compile_gsub_plan_program(&sb,&sp,n,None,Default::default()).unwrap();
    let gp=compile_gpos_plan_program(&pb,&pp,n,None,Default::default()).unwrap();
    let properties=bundled_indic_properties().unwrap();let scripts=bundled_script_properties().unwrap();
    let ps=[ShapeStageSpec{features:vec![0]}];
    let run=|text:&str,source:&SourceRun,limits,probe,work|{
        let pm=GposScalarFeatureMasks::build(&pp,source.scalars().len(),&[],Default::default())?;
        execute_half_chain_joint(&sl,&gs,&gp,source,&m,
            IndicJointRequest{text,properties:&properties,scripts:&scripts,reorder:Default::default()},
            LTR,limits,probe,JointPositionStages{masks:&pm,specs:&ps,
                limits:JointStageLimits{max_mask_work:work,..Default::default()}})
    };
    assert!(matches!(run(t,&r,JointShapeLimits{max_output_glyphs:4,..Default::default()},
        Default::default(),100),Err(Error::Limit(_))));
    assert!(matches!(run(t,&r,Default::default(),IndicProbeLimits{max_evidence_work:12,..Default::default()},100),Err(Error::Limit(_))));
    assert!(run(t,&r,Default::default(),IndicProbeLimits{max_evidence_work:13,..Default::default()},100).is_ok());
    assert!(matches!(run(t,&r,Default::default(),IndicProbeLimits{stages:JointStageLimits{max_mask_work:0,..Default::default()},..Default::default()},100),Err(Error::Limit(_))));
    assert!(matches!(run(t,&r,Default::default(),Default::default(),7),Err(Error::Limit(_))));
    for text in ["क्क्ति","र्क्त","क्क्त्","क्क्त क्त","क्\u{200d}क्त","क़्क्त"]{
        let (source,_,_)=indic_inputs(text);
        assert!(matches!(run(text,&source,Default::default(),Default::default(),100),Err(Error::Unsupported(_))),"{text}");
    }
    assert_eq!(r,before);
}


#[test]fn mixed_chain_joint_native_permutation_and_origins(){
    let f=parse_font(INDIC_FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let properties=bundled_indic_properties().unwrap();let scripts=bundled_script_properties().unwrap();
    let pl=parse_gpos_layout(face.table(*b"GPOS").unwrap(),Default::default()).unwrap();
    let pp=build_gpos_base_plan(&pl,*b"dev2",None,&[],Default::default()).unwrap().unwrap();
    let ps=if pp.features.is_empty(){vec![]}else{vec![ShapeStageSpec{features:pp.features.clone()}]};
    let position=FaceStageRequest{specs:&ps,overrides:&[],masks:Default::default(),stages:Default::default()};
    let metrics=parse_font_metrics(face,Default::default()).unwrap();
    for t in ["र्क्त","र्क्क्त","र्स्त"]{
        for flow in [LTR,RTL]{
            let o=FaceShapeOptions{script:*b"dev2",language:None,substitution_tags:&[*b"rphf",*b"half"],
                positioning_tags:&[],alternates:&[],flow,allow_missing_glyphs:false,require_requested_features:true};
            let x=match shape_font_face_mixed_chain_after_base(face,o,Default::default(),position,
                IndicJointRequest{text:t,properties:&properties,scripts:&scripts,reorder:Default::default()},Default::default()){
                Ok(x)=>x.shaped,Err(Error::Unsupported(_))=>continue,Err(e)=>panic!("{e:?}"),
            };
            let n=x.logical_glyphs.len();let mut expected=x.logical_glyphs.clone();expected.rotate_left(1);
            assert_eq!(x.shaped.substitution.expansion.execution.glyphs,expected);
            for (i,&old) in x.placement.order.iter().enumerate(){assert_eq!(x.placement.inverse[old],i);}
            assert_eq!(x.shaped.provenance.glyphs()[n-1].sources(),&[0,1]);
            assert_eq!(x.shaped.provenance.glyphs()[n-2].sources(),&[2*n-2]);
            let mut pen=0;
            for (i,g) in x.shaped.provenance.glyphs().iter().enumerate(){
                let w=i32::from(metrics.glyph(g.glyph_id).unwrap().advance_width);
                assert_eq!(x.shaped.design_advances[i],(w,0));
                if flow==RTL{pen-=w;}
                assert_eq!(x.shaped.positioning.design_origins[i],(pen,0));
                if flow==LTR{pen+=w;}
            }
        }
    }
}


fn mixed_joint_fixture(ra:u16,ka:u16,h:u16)->Vec<u8>{
    let mut b=vec![0,1,0,0,0,0,0,0,0,0];
    fn w(b:&mut Vec<u8>,v:u16){b.extend(v.to_be_bytes());}
    fn set(b:&mut [u8],at:usize,v:usize){b[at..at+2].copy_from_slice(&(v as u16).to_be_bytes());}
    let at=b.len();set(&mut b,4,at);w(&mut b,1);b.extend(b"dev2");w(&mut b,8);
    for v in [4,0,0,0xffff,2,0,1]{w(&mut b,v);}
    let at=b.len();set(&mut b,6,at);w(&mut b,2);
    for (tag,rel) in [(b"half",14),(b"rphf",20)]{b.extend(tag);w(&mut b,rel);}
    for v in [0,1,0,0,1,1]{w(&mut b,v);}
    let at=b.len();set(&mut b,8,at);for v in [2,6,36]{w(&mut b,v);}
    for (from,to) in [(ka,20),(ra,21)]{
        for v in [4,0,1,8,1,8,1,14,1,1,from,1,4,to,2,h]{w(&mut b,v);}
    }
    // Each lookup occupies 32 bytes, including its header.
    set(&mut b,at+4,38);
    b
}
#[test]fn mixed_joint_synthetic_masks_coordinates_and_budget(){
    let t="र्क्क्त";let (r,m,n)=indic_inputs(t);
    let sb=mixed_joint_fixture(r.glyphs()[0].glyph_id,r.glyphs()[2].glyph_id,r.glyphs()[1].glyph_id);
    let base=r.glyphs()[6].glyph_id;assert!(![20,21].contains(&base));
    let pb=dual_one_feature(*b"kern",1,0,&[1,8,4,10,1,2,20,21]);
    let sl=parse_gsub_layout(&sb,Default::default()).unwrap();
    let pl=parse_gpos_layout(&pb,Default::default()).unwrap();
    let sp=build_gsub_base_plan(&sl,*b"dev2",None,&[*b"rphf",*b"half"],Default::default()).unwrap().unwrap();
    let pp=build_gpos_base_plan(&pl,*b"DFLT",None,&[*b"kern"],Default::default()).unwrap().unwrap();
    let gs=compile_gsub_plan_program(&sb,&sp,n,None,Default::default()).unwrap();
    let gp=compile_gpos_plan_program(&pb,&pp,n,None,Default::default()).unwrap();
    let ps=[ShapeStageSpec{features:vec![0]}];
    let properties=bundled_indic_properties().unwrap();let scripts=bundled_script_properties().unwrap();
    let run=|overrides:&[FeatureMaskOverride],flow,probe:IndicProbeLimits|{
        let pm=GposScalarFeatureMasks::build(&pp,7,overrides,Default::default())?;
        execute_mixed_chain_joint(&sl,&gs,&gp,&r,&m,
            IndicJointRequest{text:t,properties:&properties,scripts:&scripts,reorder:Default::default()},
            flow,Default::default(),probe,JointPositionStages{masks:&pm,specs:&ps,limits:Default::default()})
    };
    for flow in [LTR,RTL]{
        for (overrides,delta) in [(vec![],[10,10,0,10]),(vec![dual_disable(0,1,2)],[10,10,0,0]),
            (vec![dual_disable(0,3,4)],[0,10,0,10]),(vec![dual_disable(0,4,5)],[10,0,0,10]),
            (vec![dual_disable(0,6,7)],[10,10,0,10])]{
            let x=run(&overrides,flow,Default::default()).unwrap();
            assert_eq!(x.logical_glyphs,vec![21,20,20,base]);
            assert_eq!(x.placement.order,vec![1,2,3,0]);assert_eq!(x.placement.inverse,vec![3,0,1,2]);
            let out=x.shaped;
            assert_eq!(out.substitution.expansion.execution.glyphs,vec![20,20,base,21]);
            let sources=[&[2,3][..],&[4,5],&[6],&[0,1]];
            assert_eq!(out.positioning.adjustments.iter().map(|a|a.design.x_advance).collect::<Vec<_>>(),delta.to_vec());
            let mut pen=0;
            for (i,g) in out.provenance.glyphs().iter().enumerate(){
                assert_eq!(g.sources(),sources[i]);
                let w=i32::from(m.glyph(g.glyph_id).unwrap().advance_width);
                assert_eq!(out.design_advances[i],(w,0));
                if flow==RTL{pen-=w+delta[i];}
                assert_eq!(out.positioning.design_origins[i],(pen,0));
                if flow==LTR{pen+=w+delta[i];}
            }
        }
    }
    assert!(matches!(run(&[],LTR,IndicProbeLimits{max_evidence_work:17,..Default::default()}),Err(Error::Limit(_))));
    assert!(run(&[],LTR,IndicProbeLimits{max_evidence_work:18,..Default::default()}).is_ok());
}


#[test]fn mixed_matra_joint_native_permutation_and_origins(){
    let f=parse_font(INDIC_FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let properties=bundled_indic_properties().unwrap();let scripts=bundled_script_properties().unwrap();
    let pl=parse_gpos_layout(face.table(*b"GPOS").unwrap(),Default::default()).unwrap();
    let pp=build_gpos_base_plan(&pl,*b"dev2",None,&[],Default::default()).unwrap().unwrap();
    let ps=if pp.features.is_empty(){vec![]}else{vec![ShapeStageSpec{features:pp.features.clone()}]};
    let position=FaceStageRequest{specs:&ps,overrides:&[],masks:Default::default(),stages:Default::default()};
    let metrics=parse_font_metrics(face,Default::default()).unwrap();
    for t in ["र्क्ति","र्क्क्ति","र्स्ति"]{
        for flow in [LTR,RTL]{
            let o=FaceShapeOptions{script:*b"dev2",language:None,substitution_tags:&[*b"rphf",*b"half"],
                positioning_tags:&[],alternates:&[],flow,allow_missing_glyphs:false,require_requested_features:true};
            let x=shape_font_face_mixed_prebase_matra(face,o,Default::default(),position,
                IndicJointRequest{text:t,properties:&properties,scripts:&scripts,reorder:Default::default()},Default::default()).unwrap().shaped;
            let n=x.logical_glyphs.len();let scalar_count=t.chars().count();
            let mut order=vec![n-1];order.extend(1..n-1);order.push(0);
            assert_eq!(x.placement.order,order);
            assert_eq!(x.placement.base_glyph,n-2);
            let expected:Vec<_>=order.iter().map(|&i|x.logical_glyphs[i]).collect();
            assert_eq!(x.shaped.substitution.expansion.execution.glyphs,expected);
            for (i,&old) in order.iter().enumerate(){assert_eq!(x.placement.inverse[old],i);}
            assert_eq!(x.shaped.provenance.glyphs()[0].sources(),&[scalar_count-1]);
            assert_eq!(x.shaped.provenance.glyphs()[n-2].sources(),&[scalar_count-2]);
            assert_eq!(x.shaped.provenance.glyphs()[n-1].sources(),&[0,1]);
            assert_eq!(x.glyph_masks[0],0);assert_eq!(x.glyph_masks[n-2],0);
            let mut pen=0;
            for (i,g) in x.shaped.provenance.glyphs().iter().enumerate(){
                if i>0&&i<n-2{assert_eq!(g.sources(),&[2*i,2*i+1]);}
                let w=i32::from(metrics.glyph(g.glyph_id).unwrap().advance_width);
                assert_eq!(x.shaped.design_advances[i],(w,0));
                if flow==RTL{pen-=w;}
                assert_eq!(x.shaped.positioning.design_origins[i],(pen,0));
                if flow==LTR{pen+=w;}
            }
        }
    }
}


#[test]fn mixed_matra_synthetic_masks_coordinates_and_budget(){
    let t="र्क्क्ति";let (r,m,n)=indic_inputs(t);
    let sb=mixed_joint_fixture(r.glyphs()[0].glyph_id,r.glyphs()[2].glyph_id,r.glyphs()[1].glyph_id);
    let base=r.glyphs()[6].glyph_id;assert!(![20,21].contains(&base));
    let matra=r.glyphs()[7].glyph_id;assert!(![20,21,base].contains(&matra));
    let mut coverage=[20,21,matra];coverage.sort_unstable();
    let pb=dual_one_feature(*b"kern",1,0,&[1,8,4,10,1,3,coverage[0],coverage[1],coverage[2]]);
    let sl=parse_gsub_layout(&sb,Default::default()).unwrap();
    let pl=parse_gpos_layout(&pb,Default::default()).unwrap();
    let sp=build_gsub_base_plan(&sl,*b"dev2",None,&[*b"rphf",*b"half"],Default::default()).unwrap().unwrap();
    let pp=build_gpos_base_plan(&pl,*b"DFLT",None,&[*b"kern"],Default::default()).unwrap().unwrap();
    let gs=compile_gsub_plan_program(&sb,&sp,n,None,Default::default()).unwrap();
    let gp=compile_gpos_plan_program(&pb,&pp,n,None,Default::default()).unwrap();
    let ps=[ShapeStageSpec{features:vec![0]}];
    let properties=bundled_indic_properties().unwrap();let scripts=bundled_script_properties().unwrap();
    let run=|overrides:&[FeatureMaskOverride],flow,probe:IndicProbeLimits|{
        let pm=GposScalarFeatureMasks::build(&pp,8,overrides,Default::default())?;
        execute_mixed_matra_joint(&sl,&gs,&gp,&r,&m,
            IndicJointRequest{text:t,properties:&properties,scripts:&scripts,reorder:Default::default()},
            flow,Default::default(),probe,JointPositionStages{masks:&pm,specs:&ps,limits:Default::default()})
    };
    for flow in [LTR,RTL]{
        for (overrides,delta) in [(vec![],[10,10,10,0,10]),(vec![dual_disable(0,1,2)],[10,10,10,0,0]),
            (vec![dual_disable(0,3,4)],[10,0,10,0,10]),(vec![dual_disable(0,4,5)],[10,10,0,0,10]),
            (vec![dual_disable(0,6,7)],[10,10,10,0,10]),(vec![dual_disable(0,7,8)],[0,10,10,0,10])]{
            let x=run(&overrides,flow,Default::default()).unwrap();
            assert_eq!(x.logical_glyphs,vec![21,20,20,base,matra]);
            assert_eq!(x.placement.order,vec![4,1,2,3,0]);assert_eq!(x.placement.inverse,vec![4,1,2,3,0]);
            let out=x.shaped;
            assert_eq!(out.substitution.expansion.execution.glyphs,vec![matra,20,20,base,21]);
            let sources=[&[7][..],&[2,3],&[4,5],&[6],&[0,1]];
            assert_eq!(out.positioning.adjustments.iter().map(|a|a.design.x_advance).collect::<Vec<_>>(),delta.to_vec());
            let mut pen=0;
            for (i,g) in out.provenance.glyphs().iter().enumerate(){
                assert_eq!(g.sources(),sources[i]);
                let w=i32::from(m.glyph(g.glyph_id).unwrap().advance_width);
                assert_eq!(out.design_advances[i],(w,0));
                if flow==RTL{pen-=w+delta[i];}
                assert_eq!(out.positioning.design_origins[i],(pen,0));
                if flow==LTR{pen+=w+delta[i];}
            }
        }
    }
    assert!(matches!(run(&[],LTR,IndicProbeLimits{max_evidence_work:20,..Default::default()}),Err(Error::Limit(_))));
    assert!(run(&[],LTR,IndicProbeLimits{max_evidence_work:21,..Default::default()}).is_ok());
}


#[test]fn mixed_matra_variant_joint_native_metrics(){
    let f=parse_font(INDIC_FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let properties=bundled_indic_properties().unwrap();let scripts=bundled_script_properties().unwrap();
    let pl=parse_gpos_layout(face.table(*b"GPOS").unwrap(),Default::default()).unwrap();
    let pp=build_gpos_base_plan(&pl,*b"dev2",None,&[],Default::default()).unwrap().unwrap();
    let ps=if pp.features.is_empty(){vec![]}else{vec![ShapeStageSpec{features:pp.features.clone()}]};
    let position=FaceStageRequest{specs:&ps,overrides:&[],masks:Default::default(),stages:Default::default()};
    let metrics=parse_font_metrics(face,Default::default()).unwrap();
    let mut report=String::new();
    for (t,selected) in [("र्क्ति",555),("र्क्क्ति",556),("र्स्ति",553)]{
        for flow in [LTR,RTL]{
            let o=FaceShapeOptions{script:*b"dev2",language:None,substitution_tags:&[*b"rphf",*b"half"],
                positioning_tags:&[],alternates:&[],flow,allow_missing_glyphs:false,require_requested_features:true};
            let x=shape_font_face_mixed_matra_variant(face,o,Default::default(),position,
                IndicJointRequest{text:t,properties:&properties,scripts:&scripts,reorder:Default::default()},Default::default(),Default::default()).unwrap().shaped;
            let n=x.logical_glyphs.len();let scalar_count=t.chars().count();
            let mut order=vec![n-1];order.extend(1..n-1);order.push(0);
            assert_eq!(x.placement.order,order);
            assert_eq!(x.placement.base_glyph,n-2);
            let mut expected:Vec<_>=order.iter().map(|&i|x.logical_glyphs[i]).collect();
            assert_eq!(expected[0],32);expected[0]=selected;
            assert_eq!(x.shaped.provenance.glyphs()[0].glyph_id,selected);
            assert_eq!(x.shaped.substitution.expansion.execution.glyphs,expected);
            for (i,&old) in order.iter().enumerate(){assert_eq!(x.placement.inverse[old],i);}
            assert_eq!(x.shaped.provenance.glyphs()[0].sources(),&[scalar_count-1]);
            assert_eq!(x.shaped.provenance.glyphs()[n-2].sources(),&[scalar_count-2]);
            assert_eq!(x.shaped.provenance.glyphs()[n-1].sources(),&[0,1]);
            assert_eq!(x.glyph_masks[0],0);assert_eq!(x.glyph_masks[n-2],0);
            if flow==LTR{
                let ids=x.shaped.substitution.expansion.execution.glyphs.iter().map(|v|v.to_string()).collect::<Vec<_>>().join(",");
                let widths=x.shaped.design_advances.iter().map(|v|v.0.to_string()).collect::<Vec<_>>().join(",");
                let origins=x.shaped.positioning.design_origins.iter().map(|v|format!("{}:{}",v.0,v.1)).collect::<Vec<_>>().join(",");
                let sources=x.shaped.provenance.glyphs().iter().map(|g|g.sources().iter().map(|v|v.to_string()).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join(";");
                report.push_str(&format!("{t}\t{ids}\t{widths}\t{origins}\t{sources}\n"));
            }
            let mut pen=0;
            for (i,g) in x.shaped.provenance.glyphs().iter().enumerate(){
                if i>0&&i<n-2{assert_eq!(g.sources(),&[2*i,2*i+1]);}
                let w=i32::from(metrics.glyph(g.glyph_id).unwrap().advance_width);
                assert_eq!(x.shaped.design_advances[i],(w,0));
                if flow==RTL{pen-=w;}
                assert_eq!(x.shaped.positioning.design_origins[i],(pen,0));
                if flow==LTR{pen+=w;}
            }
        }
    }
    let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/matra-joint-pres-only.tsv");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();std::fs::write(path,report).unwrap();
}


#[test]fn mixed_matra_variant_native_with_synthetic_gpos_masks_and_limits(){
    let t="र्क्क्ति";let (r,m,n)=indic_inputs(t);
    let f=parse_font(INDIC_FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let sb=face.table(*b"GSUB").unwrap();
    let sl=parse_gsub_layout(sb,Default::default()).unwrap();
    let gd=face.table(*b"GDEF").map(|b|parse_gdef_with_mark_set_limits(b,n,Default::default(),Default::default()).unwrap());
    let sp=build_gsub_base_plan(&sl,*b"dev2",None,&[*b"rphf",*b"half"],Default::default()).unwrap().unwrap();
    let vp=build_gsub_base_plan(&sl,*b"dev2",None,&[*b"pres"],Default::default()).unwrap().unwrap();
    let gs=compile_gsub_plan_program(sb,&sp,n,gd.as_ref(),Default::default()).unwrap();
    let variant=compile_gsub_plan_program(sb,&vp,n,gd.as_ref(),Default::default()).unwrap();
    let pb=dual_one_feature(*b"kern",1,0,&[1,8,4,10,1,3,232,506,556]);
    let pl=parse_gpos_layout(&pb,Default::default()).unwrap();
    let pp=build_gpos_base_plan(&pl,*b"DFLT",None,&[*b"kern"],Default::default()).unwrap().unwrap();
    let gp=compile_gpos_plan_program(&pb,&pp,n,None,Default::default()).unwrap();
    let ps=[ShapeStageSpec{features:vec![0]}];
    let properties=bundled_indic_properties().unwrap();let scripts=bundled_script_properties().unwrap();
    let run=|overrides:&[FeatureMaskOverride],flow,vl:GsubProgramExecLimits|{
        let pm=GposScalarFeatureMasks::build(&pp,8,overrides,Default::default())?;
        execute_mixed_matra_variant_joint(&sl,&gs,&gp,&r,&m,
            IndicJointRequest{text:t,properties:&properties,scripts:&scripts,reorder:Default::default()},
            flow,Default::default(),Default::default(),
            JointPositionStages{masks:&pm,specs:&ps,limits:Default::default()},&variant,vl)
    };
    for flow in [LTR,RTL]{
        for (overrides,delta) in [(vec![],[10,10,10,0,10]),(vec![dual_disable(0,7,8)],[0,10,10,0,10]),
            (vec![dual_disable(0,3,4)],[10,0,10,0,10]),(vec![dual_disable(0,4,5)],[10,10,0,0,10]),
            (vec![dual_disable(0,1,2)],[10,10,10,0,0])]{
            let x=run(&overrides,flow,Default::default()).unwrap();
            assert_eq!(x.logical_glyphs,vec![506,232,232,71,32]);
            let out=x.shaped;
            assert_eq!(out.substitution.expansion.execution.glyphs,vec![556,232,232,71,506]);
            let sources=[&[7][..],&[2,3],&[4,5],&[6],&[0,1]];
            assert_eq!(out.positioning.adjustments.iter().map(|a|a.design.x_advance).collect::<Vec<_>>(),delta.to_vec());
            let mut pen=0;
            for (i,g) in out.provenance.glyphs().iter().enumerate(){
                assert_eq!(g.sources(),sources[i]);
                let w=i32::from(m.glyph(g.glyph_id).unwrap().advance_width);
                assert_eq!(out.design_advances[i],(w,0));
                if flow==RTL{pen-=w+delta[i];}
                assert_eq!(out.positioning.design_origins[i],(pen,0));
                if flow==LTR{pen+=w+delta[i];}
            }
        }
    }
    let mut vl=GsubProgramExecLimits::default();vl.expansion.context.max_glyphs=4;
    assert!(matches!(run(&[],LTR,vl),Err(Error::Limit(_))));
    vl.expansion.context.max_glyphs=5;
    assert!(run(&[],LTR,vl).is_ok());
}


// Native positioning feature isolation: preserve the same substituted
// occurrence sequence and measure each optional feature independently.
#[test]fn mixed_matra_native_spacing_feature_diagnostics(){
    let f=parse_font(INDIC_FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let properties=bundled_indic_properties().unwrap();let scripts=bundled_script_properties().unwrap();
    let pl=parse_gpos_layout(face.table(*b"GPOS").unwrap(),Default::default()).unwrap();
    let mut report=String::new();
    for tag in [*b"kern",*b"dist",*b"abvm",*b"blwm"]{
        let name=std::str::from_utf8(&tag).unwrap();
        let pp=build_gpos_base_plan(&pl,*b"dev2",None,&[tag],Default::default()).unwrap().unwrap();
        if pp.unavailable_tags.contains(&tag){
            report.push_str(&format!("INDIC_SPACING {name} unavailable\n"));continue;
        }
        let ps=vec![ShapeStageSpec{features:pp.features.clone()}];
        let position=FaceStageRequest{specs:&ps,overrides:&[],masks:Default::default(),stages:Default::default()};
        for (t,expected) in [("र्क्ति",vec![555,232,71,506]),("र्क्क्ति",vec![556,232,232,71,506]),("र्स्ति",vec![553,256,71,506])]{
            let o=FaceShapeOptions{script:*b"dev2",language:None,substitution_tags:&[*b"rphf",*b"half"],
                positioning_tags:&[tag],alternates:&[],flow:LTR,allow_missing_glyphs:false,require_requested_features:true};
            match shape_font_face_mixed_matra_variant(face,o,Default::default(),position,
                IndicJointRequest{text:t,properties:&properties,scripts:&scripts,reorder:Default::default()},Default::default(),Default::default()){
                Ok(x)=>{
                    let x=x.shaped.shaped;
                    assert_eq!(x.substitution.expansion.execution.glyphs,expected);
                    let advances:Vec<_>=x.design_advances.iter().zip(&x.positioning.adjustments)
                        .map(|(w,a)|w.0+a.design.x_advance).collect();
                    let delta:Vec<_>=x.positioning.adjustments.iter().map(|a|a.design.x_advance).collect();
                    report.push_str(&format!("INDIC_SPACING {name} {t} advances={advances:?} delta={delta:?} origins={:?}\n",x.positioning.design_origins));
                }
                Err(Error::Unsupported(reason))=>report.push_str(&format!("INDIC_SPACING {name} {t} excluded {reason}\n")),
                Err(e)=>panic!("native spacing {name} {t}: {e:?}"),
            }
        }
    }
    let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/indic-spacing-native.txt");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();std::fs::write(path,report).unwrap();
}


// C4.6h12h: mandatory native dist parity for the independently matched
// HarfBuzz sample from CI #277. Reference values are test-only.
#[test]fn mixed_matra_native_dist_exact_reference(){
    let f=parse_font(INDIC_FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let properties=bundled_indic_properties().unwrap();let scripts=bundled_script_properties().unwrap();
    let pl=parse_gpos_layout(face.table(*b"GPOS").unwrap(),Default::default()).unwrap();
    let pp=build_gpos_base_plan(&pl,*b"dev2",None,&[*b"dist"],Default::default()).unwrap().unwrap();
    assert!(!pp.unavailable_tags.contains(b"dist"));
    let ps=[ShapeStageSpec{features:pp.features.clone()}];
    let position=FaceStageRequest{specs:&ps,overrides:&[],masks:Default::default(),stages:Default::default()};
    let o=FaceShapeOptions{script:*b"dev2",language:None,substitution_tags:&[*b"rphf",*b"half"],
        positioning_tags:&[*b"dist"],alternates:&[],flow:LTR,allow_missing_glyphs:false,require_requested_features:true};
    let x=shape_font_face_mixed_matra_variant(face,o,Default::default(),position,
        IndicJointRequest{text:"र्क्क्ति",properties:&properties,scripts:&scripts,reorder:Default::default()},Default::default(),Default::default()).unwrap().shaped.shaped;
    assert_eq!(x.substitution.expansion.execution.glyphs,vec![556,232,232,71,506]);
    let advances:Vec<_>=x.design_advances.iter().zip(&x.positioning.adjustments)
        .map(|(w,a)|(w.0+a.design.x_advance,w.1+a.design.y_advance)).collect();
    assert_eq!(advances,vec![(259,0),(545,0),(536,0),(570,0),(0,0)]);
    assert_eq!(x.positioning.design_origins,vec![(0,0),(259,0),(804,0),(1340,0),(1910,0)]);
    let sources=[&[7][..],&[2,3],&[4,5],&[6],&[0,1]];
    for (g,s) in x.provenance.glyphs().iter().zip(sources){assert_eq!(g.sources(),s);}
}


// C4.6h12k: joint native GSUB pres/abvs and GPOS dist, compared to
// independent HarfBuzz design-unit reference from CI #279.
#[test]fn mixed_matra_reph_dist_joint_exact_reference(){
    let f=parse_font(INDIC_FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let properties=bundled_indic_properties().unwrap();let scripts=bundled_script_properties().unwrap();
    let pl=parse_gpos_layout(face.table(*b"GPOS").unwrap(),Default::default()).unwrap();
    let pp=build_gpos_base_plan(&pl,*b"dev2",None,&[*b"dist"],Default::default()).unwrap().unwrap();
    assert!(!pp.unavailable_tags.contains(b"dist"));
    let ps=[ShapeStageSpec{features:pp.features.clone()}];
    let mut report=String::new();
    for (t,ids,widths,origins) in [
        ("र्क्ति",vec![600,232,71,785],vec![259,536,570,0],vec![0,259,795,1365]),
        ("र्क्क्ति",vec![556,232,232,71,506],vec![259,545,536,570,0],vec![0,259,804,1340,1910]),
        ("र्स्ति",vec![598,256,71,785],vec![259,389,570,0],vec![0,259,648,1218]),
    ]{
        let position=FaceStageRequest{specs:&ps,overrides:&[],masks:Default::default(),stages:Default::default()};
        let o=FaceShapeOptions{script:*b"dev2",language:None,substitution_tags:&[*b"rphf",*b"half"],
            positioning_tags:&[*b"dist"],alternates:&[],flow:LTR,allow_missing_glyphs:false,require_requested_features:true};
        let x=shape_font_face_mixed_matra_reph_variant(face,o,Default::default(),position,
            IndicJointRequest{text:t,properties:&properties,scripts:&scripts,reorder:Default::default()},Default::default(),Default::default()).unwrap().shaped.shaped;
        assert_eq!(x.substitution.expansion.execution.glyphs,ids,"{t}");
        let advances:Vec<_>=x.design_advances.iter().zip(&x.positioning.adjustments)
            .map(|(w,a)|(w.0+a.design.x_advance,w.1+a.design.y_advance)).collect();
        assert_eq!(advances,widths.iter().map(|&w|(w,0)).collect::<Vec<_>>(),"{t}");
        assert_eq!(x.positioning.design_origins,origins.iter().map(|&p|(p,0)).collect::<Vec<_>>(),"{t}");
        let n=ids.len();let scalars=t.chars().count();
        let glyphs=x.provenance.glyphs();
        assert_eq!(glyphs.len(),n);
        assert_eq!(glyphs[0].sources(),&[scalars-1]);
        assert_eq!(glyphs[n-2].sources(),&[scalars-2]);
        assert_eq!(glyphs[n-1].sources(),&[0,1]);
        for i in 1..n-2{assert_eq!(glyphs[i].sources(),&[2*i,2*i+1]);}
        for (g,id) in glyphs.iter().zip(&ids){assert_eq!(g.glyph_id,*id);}
        let ids=x.substitution.expansion.execution.glyphs.iter().map(|v|v.to_string()).collect::<Vec<_>>().join(",");
        assert!(advances.iter().all(|v|v.1==0));
        let widths=advances.iter().map(|v|v.0.to_string()).collect::<Vec<_>>().join(",");
        let origins=x.positioning.design_origins.iter().map(|v|format!("{}:{}",v.0,v.1)).collect::<Vec<_>>().join(",");
        let sources=glyphs.iter().map(|g|g.sources().iter().map(|v|v.to_string()).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join(";");
        report.push_str(&format!("{t}\t{ids}\t{widths}\t{origins}\t{sources}\n"));
    }
    let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/matra-joint-reference.tsv");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();std::fs::write(path,report).unwrap();
}


// Native scope report: strict ownership can reject contracted glyphs that
// GDEF classifies as marks or bases rather than ligatures. No forced success.
#[test]fn mixed_matra_reph_native_attachment_scope(){
    let f=parse_font(INDIC_FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let properties=bundled_indic_properties().unwrap();let scripts=bundled_script_properties().unwrap();
    let pl=parse_gpos_layout(face.table(*b"GPOS").unwrap(),Default::default()).unwrap();
    let mut report=String::new();
    let domain=u32::from(parse_font_metrics(face,Default::default()).unwrap().maxp().glyph_count);
    let gd=parse_gdef_with_mark_set_limits(face.table(*b"GDEF").unwrap(),domain,Default::default(),Default::default()).unwrap();
    // Inspect final IDs using the already verified non-traced dist path,
    // independently of whether the strict attachment path admits them.
    for (t,expected) in [("र्क्ति",vec![600,232,71,785]),("र्क्क्ति",vec![556,232,232,71,506]),("र्स्ति",vec![598,256,71,785])]{
        let pp=build_gpos_base_plan(&pl,*b"dev2",None,&[*b"dist"],Default::default()).unwrap().unwrap();
        let ps=[ShapeStageSpec{features:pp.features.clone()}];
        let position=FaceStageRequest{specs:&ps,overrides:&[],masks:Default::default(),stages:Default::default()};
        let o=FaceShapeOptions{script:*b"dev2",language:None,substitution_tags:&[*b"rphf",*b"half"],
            positioning_tags:&[*b"dist"],alternates:&[],flow:LTR,allow_missing_glyphs:false,require_requested_features:true};
        let out=shape_font_face_mixed_matra_reph_variant(face,o,Default::default(),position,
            IndicJointRequest{text:t,properties:&properties,scripts:&scripts,reorder:Default::default()},Default::default(),Default::default()).unwrap().shaped.shaped;
        assert_eq!(out.substitution.expansion.execution.glyphs,expected);
        for g in out.provenance.glyphs(){
            let class=gd.glyph_class(g.glyph_id).unwrap();
            report.push_str(&format!("INDIC_GDEF {t} glyph={} class={class:?} sources={:?}\n",g.glyph_id,g.sources()));
        }
    }
    for tag in [*b"dist",*b"abvm",*b"blwm"]{
        let pp=build_gpos_base_plan(&pl,*b"dev2",None,&[tag],Default::default()).unwrap().unwrap();
        assert!(!pp.unavailable_tags.contains(&tag));
        let ps=[ShapeStageSpec{features:pp.features.clone()}];
        for (t,ids) in [("र्क्ति",vec![600,232,71,785]),("र्क्क्ति",vec![556,232,232,71,506]),("र्स्ति",vec![598,256,71,785])]{
            let position=FaceStageRequest{specs:&ps,overrides:&[],masks:Default::default(),stages:Default::default()};
            let o=FaceShapeOptions{script:*b"dev2",language:None,substitution_tags:&[*b"rphf",*b"half"],
                positioning_tags:&[tag],alternates:&[],flow:LTR,allow_missing_glyphs:false,require_requested_features:true};
            let name=std::str::from_utf8(&tag).unwrap();
            match shape_font_face_mixed_matra_reph_variant_with_ligatures(face,o,Default::default(),position,
                IndicJointRequest{text:t,properties:&properties,scripts:&scripts,reorder:Default::default()},
                Default::default(),Default::default(),Default::default()){
                Ok(out)=>{
                    let x=out.shaped.shaped;
                    assert_eq!(x.substitution.expansion.execution.glyphs,ids);
                    assert!(x.provenance.ligature_trace_stats().is_some());
                    if tag==*b"dist"{
                        let widths:Vec<_>=x.design_advances.iter().zip(&x.positioning.adjustments).map(|(w,a)|w.0+a.design.x_advance).collect();
                        let expected=match t{"र्क्ति"=>vec![259,536,570,0],"र्क्क्ति"=>vec![259,545,536,570,0],_=>vec![259,389,570,0]};
                        assert_eq!(widths,expected);
                    }
                    report.push_str(&format!("INDIC_ATTACHMENT {name} {t} admitted origins={:?} edges={:?}\n",x.positioning.design_origins,x.positioning.edges));
                }
                
                Err(e)=>panic!("Indic attachment {name} {t}: {e:?}"),
            }
        }
    }
    let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/indic-attachment-native.txt");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();std::fs::write(path,report).unwrap();
}


#[test]fn mixed_matra_reph_all_positioning_exact_reference(){
    let f=parse_font(INDIC_FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let properties=bundled_indic_properties().unwrap();let scripts=bundled_script_properties().unwrap();
    let pl=parse_gpos_layout(face.table(*b"GPOS").unwrap(),Default::default()).unwrap();
    let tags=[*b"dist",*b"abvm",*b"blwm"];
    let pp=build_gpos_base_plan(&pl,*b"dev2",None,&tags,Default::default()).unwrap().unwrap();
    assert!(pp.unavailable_tags.is_empty());
    let mut ps=Vec::new();
    for tag in tags{
        let features=pp.features.iter().copied().filter(|&i|pl.features[i as usize].tag==tag).collect::<Vec<_>>();
        assert!(!features.is_empty());
        ps.push(ShapeStageSpec{features});
    }
    let mut report=String::new();
    for (t,ids,widths,origins) in [
        ("र्क्ति",vec![600,232,71,785],vec![259,536,570,0],vec![0,259,795,1365]),
        ("र्क्क्ति",vec![556,232,232,71,506],vec![259,545,536,570,0],vec![0,259,804,1340,1910]),
        ("र्स्ति",vec![598,256,71,785],vec![259,389,570,0],vec![0,259,648,1218]),
    ]{
        let position=FaceStageRequest{specs:&ps,overrides:&[],masks:Default::default(),stages:Default::default()};
        let o=FaceShapeOptions{script:*b"dev2",language:None,substitution_tags:&[*b"rphf",*b"half"],
            positioning_tags:&tags,alternates:&[],flow:LTR,allow_missing_glyphs:false,require_requested_features:true};
        let x=shape_font_face_mixed_matra_reph_variant_with_ligatures(face,o,Default::default(),position,
            IndicJointRequest{text:t,properties:&properties,scripts:&scripts,reorder:Default::default()},Default::default(),Default::default(),Default::default()).unwrap().shaped.shaped;
        assert_eq!(x.substitution.expansion.execution.glyphs,ids,"{t}");
        let advances:Vec<_>=x.design_advances.iter().zip(&x.positioning.adjustments)
            .map(|(w,a)|(w.0+a.design.x_advance,w.1+a.design.y_advance)).collect();
        assert_eq!(advances,widths.iter().map(|&w|(w,0)).collect::<Vec<_>>(),"{t}");
        let actual:Vec<_>=x.positioning.design_origins.iter().zip(&x.positioning.adjustments)
            .map(|(p,a)|(p.0+a.design.x_placement,p.1+a.design.y_placement)).collect();
        assert_eq!(actual,origins.iter().map(|&p|(p,0)).collect::<Vec<_>>(),"{t}");
        assert!(x.provenance.ligature_trace_stats().is_some());
        if t=="र्क्क्ति"{
            let edge=x.positioning.edges.last().unwrap().as_ref().unwrap();
            assert_eq!(edge.parent,3);assert_eq!(edge.design_delta,(570,0));
        }
        let n=ids.len();let scalars=t.chars().count();
        let glyphs=x.provenance.glyphs();
        assert_eq!(glyphs.len(),n);
        assert_eq!(glyphs[0].sources(),&[scalars-1]);
        assert_eq!(glyphs[n-2].sources(),&[scalars-2]);
        assert_eq!(glyphs[n-1].sources(),&[0,1]);
        for i in 1..n-2{assert_eq!(glyphs[i].sources(),&[2*i,2*i+1]);}
        for (g,id) in glyphs.iter().zip(&ids){assert_eq!(g.glyph_id,*id);}
        let ids=x.substitution.expansion.execution.glyphs.iter().map(|v|v.to_string()).collect::<Vec<_>>().join(",");
        assert!(advances.iter().all(|v|v.1==0));
        let widths=advances.iter().map(|v|v.0.to_string()).collect::<Vec<_>>().join(",");
        let origins=actual.iter().map(|v|format!("{}:{}",v.0,v.1)).collect::<Vec<_>>().join(",");
        let sources=glyphs.iter().map(|g|g.sources().iter().map(|v|v.to_string()).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join(";");
        report.push_str(&format!("{t}\t{ids}\t{widths}\t{origins}\t{sources}\n"));
    }
    let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/matra-all-positioning-reference.tsv");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();std::fs::write(path,report).unwrap();
}


// Expanded bounded mixed-chain corpus: preserve unsupported cases and
// export actual final coordinates, not just nominal pen positions.
#[test]fn mixed_matra_expanded_native_geometry(){
    let f=parse_font(INDIC_FONT,Default::default()).unwrap();let face=f.face(0).unwrap();
    let properties=bundled_indic_properties().unwrap();let scripts=bundled_script_properties().unwrap();
    let pl=parse_gpos_layout(face.table(*b"GPOS").unwrap(),Default::default()).unwrap();
    let tags=[*b"dist",*b"abvm",*b"blwm"];
    let pp=build_gpos_base_plan(&pl,*b"dev2",None,&tags,Default::default()).unwrap().unwrap();
    let ps:Vec<_>=tags.iter().map(|tag|ShapeStageSpec{features:pp.features.iter().copied()
        .filter(|&i|pl.features[i as usize].tag==*tag).collect()}).collect();
    let mut report=String::new();
    for t in ["र्क्ति","र्क्क्ति","र्स्ति","र्ग्ति","र्च्ति","र्ज्ति","र्ण्ति","र्त्ति","र्द्ति","र्न्ति","र्प्ति","र्ब्ति","र्म्ति","र्य्ति","र्ल्ति","र्व्ति","र्श्ति","र्ष्ति","र्क्र्ति","र्क्स्ति"]{
        let position=FaceStageRequest{specs:&ps,overrides:&[],masks:Default::default(),stages:Default::default()};
        let o=FaceShapeOptions{script:*b"dev2",language:None,substitution_tags:&[*b"rphf",*b"half"],
            positioning_tags:&tags,alternates:&[],flow:LTR,allow_missing_glyphs:false,require_requested_features:true};
        match shape_font_face_mixed_matra_reph_variant_with_ligatures(face,o,Default::default(),position,
            IndicJointRequest{text:t,properties:&properties,scripts:&scripts,reorder:Default::default()},
            Default::default(),Default::default(),Default::default()){
            Ok(out)=>{
                let x=out.shaped.shaped;
                let ids=x.substitution.expansion.execution.glyphs.iter().map(|v|v.to_string()).collect::<Vec<_>>().join(",");
                let advances=x.design_advances.iter().zip(&x.positioning.adjustments)
                    .map(|(w,a)|format!("{}:{}",w.0+a.design.x_advance,w.1+a.design.y_advance)).collect::<Vec<_>>().join(",");
                let origins=x.positioning.design_origins.iter().zip(&x.positioning.adjustments)
                    .map(|(p,a)|format!("{}:{}",p.0+a.design.x_placement,p.1+a.design.y_placement)).collect::<Vec<_>>().join(",");
                let offsets=x.positioning.adjustments.iter().map(|a|format!("{}:{}",a.design.x_placement,a.design.y_placement)).collect::<Vec<_>>().join(",");
                report.push_str(&format!("{t}\tadmitted\t{ids}\t{advances}\t{origins}\t{offsets}\n"));
            }
            Err(Error::Unsupported(reason))=>report.push_str(&format!("{t}\texcluded\t{reason}\n")),
            Err(e)=>panic!("expanded Indic geometry {t}: {e:?}"),
        }
    }
    let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/indic-expanded-geometry.tsv");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();std::fs::write(path,report).unwrap();
}
