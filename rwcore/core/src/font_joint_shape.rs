//! Native GSUB -> post-substitution metrics -> GPOS pipeline.
//! Explicit compiled programs and logical SourceRun; no implicit script
//! shaping, normalization, bidi or glyph fallback. Font identity is a caller
//! contract: equal glyph domains alone do not establish same-font identity.
use crate::*;

#[derive(Debug,Clone,Copy)]
pub struct JointShapeLimits{
    pub gsub:GsubProgramExecLimits,
    pub provenance:ProvenanceLimits,
    pub gpos:GposMixedRunLimits,
    pub intervals:GposIntervalLimits,
    pub max_output_glyphs:usize,
}
impl Default for JointShapeLimits{
    fn default()->Self{Self{gsub:Default::default(),provenance:Default::default(),
        gpos:Default::default(),intervals:Default::default(),max_output_glyphs:65536}}
}
#[derive(Debug)]
pub struct JointShapeResult{
    pub substitution:GsubProgramExecResult,
    pub provenance:ProvenanceLedger,
    pub design_advances:Vec<(i32,i32)>,
    pub positioning:GposCursiveRun,
}
fn reserve<T>(v:&mut Vec<T>,n:usize)->Result<(),Error>{
    v.try_reserve_exact(n).map_err(|_|Error::Limit("joint shape allocation"))
}
/// Execute full GSUB with scalar provenance and then selected GPOS on the
/// resulting glyph IDs. Nominal horizontal widths are read after GSUB.
/// Design-only; no device scaling or Unicode mark-width normalization.
/// Type 5 GPOS is deliberately rejected until occurrence/component lineage
/// exists. MarkToMark after ligature contraction is also rejected rather
/// than conflating distinct ligature components in an unmapped mark chain.
pub fn execute_joint_shape(
    gsub:&CompiledGsubProgram<'_>,gpos:&CompiledGposProgram<'_>,
    run:&SourceRun,metrics:&FontMetrics<'_>,choices:&[GsubAlternateSelection],
    flow:GposHorizontalFlow,limits:JointShapeLimits,
)->Result<JointShapeResult,Error>{
    execute_joint_shape_inner(gsub,gpos,run,metrics,choices,flow,limits,None)
}
/// Independent budgets for opt-in automatic ligature mapping.
#[derive(Debug,Clone,Copy,Default)]
pub struct JointLigatureLimits{
    pub trace:LigatureTraceLimits,
    pub mapping:LigatureMappingLimits,
}
/// Simple ordered component mapping. GDEF must belong to the same face
/// as both compiled programs; use the same-face entry to enforce this.
pub fn execute_joint_shape_with_ligatures(
    gsub:&CompiledGsubProgram<'_>,gpos:&CompiledGposProgram<'_>,
    run:&SourceRun,metrics:&FontMetrics<'_>,gdef:&Gdef,choices:&[GsubAlternateSelection],
    flow:GposHorizontalFlow,limits:JointShapeLimits,ligatures:JointLigatureLimits,
)->Result<JointShapeResult,Error>{
    execute_joint_shape_inner(gsub,gpos,run,metrics,choices,flow,limits,Some((gdef,ligatures)))
}
fn execute_joint_shape_inner(
    gsub:&CompiledGsubProgram<'_>,gpos:&CompiledGposProgram<'_>,
    run:&SourceRun,metrics:&FontMetrics<'_>,choices:&[GsubAlternateSelection],
    flow:GposHorizontalFlow,limits:JointShapeLimits,ligatures:Option<(&Gdef,JointLigatureLimits)>,
)->Result<JointShapeResult,Error>{
    let sl=joint_preflight(gsub,gpos,run,metrics,limits,ligatures)?;
    let (substitution,provenance)=if let Some((_,l))=ligatures{
        execute_gsub_program_with_ligature_trace(gsub,run,choices,sl,limits.provenance,l.trace)?
    }else{execute_gsub_program_with_provenance(gsub,run,choices,sl,limits.provenance)?};
    finish_joint_shape(gpos,metrics,substitution,provenance,flow,limits,ligatures)
}
fn joint_preflight(gsub:&CompiledGsubProgram<'_>,gpos:&CompiledGposProgram<'_>,
    run:&SourceRun,metrics:&FontMetrics<'_>,limits:JointShapeLimits,
    ligatures:Option<(&Gdef,JointLigatureLimits)>)->Result<GsubProgramExecLimits,Error>{
    let domain=u32::from(metrics.maxp().glyph_count);
    if gsub.glyph_count()!=domain||gpos.glyph_count()!=domain{
        return Err(Error::Invalid("joint shape glyph domain"));
    }
    if let Some((gd,_))=ligatures{
        if gd.glyph_count()!=domain{return Err(Error::Invalid("joint shape GDEF domain"));}
        if gd.glyph_classes().is_none(){return Err(Error::Unsupported("joint shape missing GDEF classes"));}
    }
    if ligatures.is_none()&&gpos.lookups().iter().any(|l|l.effective_kind()==5){
        return Err(Error::Unsupported("joint shape ligature component lineage"));
    }
    if run.glyphs().len()>limits.max_output_glyphs{
        return Err(Error::Limit("joint shape input glyphs"));
    }
    // Bound expansion before the first stage, not merely before GPOS.
    let mut sl=limits.gsub;
    let cap=limits.max_output_glyphs.min(limits.gpos.marks.context.run.max_glyphs)
        .min(limits.gpos.attachments.max_glyphs).min(limits.intervals.max_glyphs);
    sl.expansion.context.max_glyphs=sl.expansion.context.max_glyphs.min(cap);
    if let Some((_,l))=ligatures{
        sl.expansion.context.max_glyphs=sl.expansion.context.max_glyphs.min(l.mapping.max_glyphs);
        if run.scalars().len()>l.mapping.max_scalars{return Err(Error::Limit("joint ligature scalars"));}
    }
    Ok(sl)
}
fn finish_joint_shape(gpos:&CompiledGposProgram<'_>,metrics:&FontMetrics<'_>,
    substitution:GsubProgramExecResult,provenance:ProvenanceLedger,flow:GposHorizontalFlow,
    limits:JointShapeLimits,ligatures:Option<(&Gdef,JointLigatureLimits)>)->Result<JointShapeResult,Error>{
    Ok(finish_joint_shape_inner(gpos,metrics,substitution,provenance,flow,limits,ligatures,None)?.0)
}
fn finish_joint_shape_inner(gpos:&CompiledGposProgram<'_>,metrics:&FontMetrics<'_>,
    substitution:GsubProgramExecResult,provenance:ProvenanceLedger,flow:GposHorizontalFlow,
    limits:JointShapeLimits,ligatures:Option<(&Gdef,JointLigatureLimits)>,
    staged:Option<JointPositionStages<'_>>,
)->Result<(JointShapeResult,Option<ShapeStageSchedule>),Error>{
    finish_joint_shape_mapped(gpos,metrics,substitution,provenance,flow,limits,ligatures,staged,false)
}
fn finish_joint_shape_mapped(gpos:&CompiledGposProgram<'_>,metrics:&FontMetrics<'_>,
    substitution:GsubProgramExecResult,provenance:ProvenanceLedger,flow:GposHorizontalFlow,
    limits:JointShapeLimits,ligatures:Option<(&Gdef,JointLigatureLimits)>,
    staged:Option<JointPositionStages<'_>>,reordered:bool,
)->Result<(JointShapeResult,Option<ShapeStageSchedule>),Error>{
    let cap=limits.max_output_glyphs.min(limits.gpos.marks.context.run.max_glyphs)
        .min(limits.gpos.attachments.max_glyphs).min(limits.intervals.max_glyphs);
    if ligatures.is_none()&&substitution.ligatures>0&&gpos.lookups().iter().any(|l|l.effective_kind()==6){
        return Err(Error::Unsupported("joint shape mark component lineage"));
    }
    let glyphs=&substitution.expansion.execution.glyphs;
    let n=glyphs.len();
    if n>cap{return Err(Error::Limit("joint shape output glyphs"));}
    if provenance.glyphs().len()!=n||provenance.glyphs().iter().zip(glyphs).any(|(g,id)|g.glyph_id!=*id){
        return Err(Error::Invalid("joint shape provenance alignment"));
    }
    let mut design_advances=Vec::new();reserve(&mut design_advances,n)?;
    for &id in glyphs{design_advances.push((i32::from(metrics.glyph(id)?.advance_width),0));}
    let mut prior=Vec::new();reserve(&mut prior,n)?;prior.resize(n,GposRunAdjustment::default());
    let mut pixels=Vec::new();reserve(&mut pixels,n)?;pixels.resize(n,(0,0));
    let sources=if let Some((gd,l))=ligatures{
        if reordered{map_reordered_gpos_ligature_sources(&provenance,gd,l.mapping)?}
        else{map_gpos_ligature_sources(&provenance,gd,l.mapping)?}
    }else{
        let mut sources=Vec::new();reserve(&mut sources,n)?;sources.resize(n,GposLigatureSource::Unmapped);sources
    };
    let (schedule,positioning)=if let Some(p)=staged{
        let (schedule,positioning)=execute_staged_gpos_joint(gpos,&provenance,p.masks,p.specs,
            p.limits.schedule,p.limits.max_mask_work,glyphs,&prior,&design_advances,&pixels,&sources,
            GposRunMode::DesignOnly,flow,limits.gpos,limits.intervals,ligatures.is_some())?;
        (Some(schedule),positioning)
    }else if ligatures.is_some(){
        (None,execute_gpos_mixed_joint_strict_ligatures(gpos,glyphs,&prior,&design_advances,&pixels,&sources,
            GposRunMode::DesignOnly,flow,limits.gpos,limits.intervals)?)
    }else{
        (None,execute_gpos_mixed_joint(gpos,glyphs,&prior,&design_advances,&pixels,&sources,
            GposRunMode::DesignOnly,flow,limits.gpos,limits.intervals)?)
    };
    Ok((JointShapeResult{substitution,provenance,design_advances,positioning},schedule))
}

/// Bounds for same-face mapping, planning, compiling and execution.
/// Parsing and execution have separate explicit resource limits.
#[derive(Debug,Clone,Copy,Default)]
pub struct FaceShapeLimits{
    pub cmap:CmapLimits,
    pub metrics:FontMetricLimits,
    pub source:SourceLimits,
    pub gdef:GdefLimits,
    pub mark_sets:MarkGlyphSetLimits,
    pub substitution_plan:GsubPlanLimits,
    pub positioning_plan:GposPlanLimits,
    pub substitution_program:GsubProgramLimits,
    pub positioning_program:GposProgramLimits,
    pub joint:JointShapeLimits,
}
/// Caller explicitly selects script, language, feature tags and flow.
/// Missing requested features are either reported or rejected; required
/// features are selected by each table's own LangSys. No implicit shaping
/// stages, default feature lists, bidi or normalization.
#[derive(Debug,Clone,Copy)]
pub struct FaceShapeOptions<'a>{
    pub script:[u8;4],
    pub language:Option<[u8;4]>,
    pub substitution_tags:&'a [[u8;4]],
    pub positioning_tags:&'a [[u8;4]],
    pub alternates:&'a [GsubAlternateSelection],
    pub flow:GposHorizontalFlow,
    pub allow_missing_glyphs:bool,
    pub require_requested_features:bool,
}
#[derive(Debug)]
pub struct FaceShapeResult{
    pub source:SourceRun,
    pub substitution_plan:GsubPlan,
    pub positioning_plan:GposPlan,
    pub units_per_em:u16,
    pub shaped:JointShapeResult,
}
/// Construct all layout inputs directly from one immutable FontFace.
/// Both GSUB and GPOS tables and selectable LangSys must exist in this
/// initial API. An empty selected feature set is valid; absent tables
/// are not silently substituted. Variation plans are base-only and their
/// flags are exposed. Type 5 positioning retains the joint-core rejection.
pub fn shape_font_face(face:&FontFace<'_>,text:&str,o:FaceShapeOptions<'_>,l:FaceShapeLimits)
    ->Result<FaceShapeResult,Error>{
    shape_font_face_inner(face,text,o,l,None)
}
/// Same-face opt-in mapping with mandatory GDEF glyph classes.
pub fn shape_font_face_with_ligatures(face:&FontFace<'_>,text:&str,o:FaceShapeOptions<'_>,
    l:FaceShapeLimits,ligatures:JointLigatureLimits)->Result<FaceShapeResult,Error>{
    shape_font_face_inner(face,text,o,l,Some(ligatures))
}
fn shape_font_face_inner(face:&FontFace<'_>,text:&str,o:FaceShapeOptions<'_>,l:FaceShapeLimits,
    ligatures:Option<JointLigatureLimits>)->Result<FaceShapeResult,Error>{
    let (source,substitution_plan,positioning_plan,units_per_em,shaped)=
        shape_font_face_execute(face,text,o,l,ligatures,|gs,gp,source,metrics,gd|{
            if let Some(ll)=ligatures{
                execute_joint_shape_with_ligatures(gs,gp,source,metrics,
                    gd.ok_or(Error::Unsupported("face shape missing GDEF"))?,o.alternates,o.flow,l.joint,ll)
            }else{execute_joint_shape(gs,gp,source,metrics,o.alternates,o.flow,l.joint)}
        })?;
    Ok(FaceShapeResult{source,substitution_plan,positioning_plan,units_per_em,shaped})
}
fn shape_font_face_execute<T>(
    face:&FontFace<'_>,text:&str,o:FaceShapeOptions<'_>,l:FaceShapeLimits,
    ligatures:Option<JointLigatureLimits>,
    execute:impl FnOnce(&CompiledGsubProgram<'_>,&CompiledGposProgram<'_>,&SourceRun,&FontMetrics<'_>,Option<&Gdef>)->Result<T,Error>,
)->Result<(SourceRun,GsubPlan,GposPlan,u16,T),Error>{
    // Fail early before font-dependent allocations if the request exceeds
    // the source byte or feature-tag budgets.
    if text.len()>l.source.max_bytes{
        return Err(Error::Limit("face shape source bytes"));
    }
    if o.substitution_tags.len()>l.substitution_plan.max_requested_tags||
       o.positioning_tags.len()>l.positioning_plan.max_requested_tags{
        return Err(Error::Limit("face shape requested tags"));
    }
    let sb=face.table(*b"GSUB").ok_or(Error::Unsupported("face shape missing GSUB"))?;
    let pb=face.table(*b"GPOS").ok_or(Error::Unsupported("face shape missing GPOS"))?;
    let metrics=parse_font_metrics(face,l.metrics)?;
    let cmap=parse_unicode_cmap(face,l.cmap)?;
    let domain=u32::from(metrics.maxp().glyph_count);
    if u32::from(cmap.glyph_count())!=domain{
        return Err(Error::Invalid("face shape glyph domain"));
    }
    let mut source_limits=l.source;
    source_limits.max_glyphs=source_limits.max_glyphs.min(l.joint.max_output_glyphs)
        .min(l.joint.gsub.expansion.context.max_glyphs)
        .min(l.joint.provenance.max_glyphs)
        .min(l.joint.gpos.marks.context.run.max_glyphs)
        .min(l.joint.gpos.attachments.max_glyphs)
        .min(l.joint.intervals.max_glyphs);
    if let Some(l)=ligatures{
        source_limits.max_glyphs=source_limits.max_glyphs.min(l.mapping.max_glyphs);
        source_limits.max_scalars=source_limits.max_scalars.min(l.mapping.max_scalars);
    }
    let source=map_source_run(text,&cmap,o.allow_missing_glyphs,source_limits)?;
    let gd=face.table(*b"GDEF").map(|b|parse_gdef_with_mark_set_limits(b,domain,l.gdef,l.mark_sets)).transpose()?;
    let sl=parse_gsub_layout(sb,l.substitution_program.compile.layout)?;
    let pl=parse_gpos_layout(pb,l.positioning_program.compile.layout)?;
    let substitution_plan=build_gsub_base_plan(&sl,o.script,o.language,o.substitution_tags,l.substitution_plan)?
        .ok_or(Error::Unsupported("face shape no GSUB language"))?;
    let positioning_plan=build_gpos_base_plan(&pl,o.script,o.language,o.positioning_tags,l.positioning_plan)?
        .ok_or(Error::Unsupported("face shape no GPOS language"))?;
    if o.require_requested_features&&(!substitution_plan.unavailable_tags.is_empty()||
       !positioning_plan.unavailable_tags.is_empty()){
        return Err(Error::Unsupported("face shape requested feature unavailable"));
    }
    let gs=compile_gsub_plan_program(sb,&substitution_plan,domain,gd.as_ref(),l.substitution_program)?;
    let gp=compile_gpos_plan_program(pb,&positioning_plan,domain,gd.as_ref(),l.positioning_program)?;
    let shaped=execute(&gs,&gp,&source,&metrics,gd.as_ref())?;
    Ok((source,substitution_plan,positioning_plan,metrics.head().units_per_em,shaped))
}

/// Stage scheduling and scalar mask execution budgets, independent of the
/// post-substitution GPOS budgets in JointShapeLimits.
#[derive(Debug,Clone,Copy)]
pub struct JointStageLimits{
    pub schedule:ShapeStageLimits,
    pub max_mask_work:usize,
}
impl Default for JointStageLimits{
    fn default()->Self{Self{schedule:Default::default(),max_mask_work:4194304}}
}
#[derive(Debug)]
pub struct StagedJointShapeResult{
    pub shaped:JointShapeResult,
    pub schedule:ShapeStageSchedule,
    pub trace:Vec<ShapeStageTrace>,
    pub glyph_masks:Vec<u64>,
    pub skipped_roots:usize,
    pub blocked_inputs:usize,
    pub mask_work:usize,
}
/// Execute explicit GSUB stages in one atomic glyph/provenance buffer,
/// then GPOS once over the final glyph stream. GSUB masks remain in the
/// GSUB feature namespace; they do NOT gate GPOS lookups. The optional
/// simple ligature path shares the strict joint attachment policy.
pub fn execute_staged_joint_shape(
    gsub:&CompiledGsubProgram<'_>,gpos:&CompiledGposProgram<'_>,
    run:&SourceRun,metrics:&FontMetrics<'_>,choices:&[GsubAlternateSelection],
    masks:&ScalarFeatureMasks,specs:&[ShapeStageSpec],flow:GposHorizontalFlow,
    limits:JointShapeLimits,stages:JointStageLimits,
    ligatures:Option<(&Gdef,JointLigatureLimits)>,
)->Result<StagedJointShapeResult,Error>{
    Ok(execute_staged_joint_shape_inner(gsub,gpos,run,metrics,choices,masks,specs,flow,
        limits,stages,ligatures,None)?.0)
}
fn execute_staged_joint_shape_inner(
    gsub:&CompiledGsubProgram<'_>,gpos:&CompiledGposProgram<'_>,
    run:&SourceRun,metrics:&FontMetrics<'_>,choices:&[GsubAlternateSelection],
    masks:&ScalarFeatureMasks,specs:&[ShapeStageSpec],flow:GposHorizontalFlow,
    limits:JointShapeLimits,stages:JointStageLimits,
    ligatures:Option<(&Gdef,JointLigatureLimits)>,position:Option<JointPositionStages<'_>>,
)->Result<(StagedJointShapeResult,Option<ShapeStageSchedule>),Error>{
    let sl=joint_preflight(gsub,gpos,run,metrics,limits,ligatures)?;
    let (schedule,result,blocked_inputs,trace)=if let Some((_,l))=ligatures{
        execute_staged_gsub_with_ligature_trace(gsub,run,choices,masks,specs,stages.schedule,
            sl,limits.provenance,stages.max_mask_work,l.trace)?
    }else{
        execute_staged_gsub_traced(gsub,run,choices,masks,specs,stages.schedule,
            sl,limits.provenance,stages.max_mask_work)?
    };
    let MaskedGsubResult{execution,provenance,glyph_masks,skipped_roots,mask_work}=result;
    let (shaped,positioning_schedule)=finish_joint_shape_inner(gpos,metrics,execution,provenance,flow,limits,ligatures,position)?;
    Ok((StagedJointShapeResult{shaped,schedule,trace,glyph_masks,skipped_roots,blocked_inputs,mask_work},positioning_schedule))
}

/// Positioning stages and masks are independent of the GSUB namespace.
#[derive(Debug,Clone,Copy)]
pub struct JointPositionStages<'a>{
    pub masks:&'a GposScalarFeatureMasks,
    pub specs:&'a [ShapeStageSpec],
    pub limits:JointStageLimits,
}
#[derive(Debug)]
pub struct DualStageShapeResult{
    pub staged:StagedJointShapeResult,
    pub positioning_schedule:ShapeStageSchedule,
}
/// Execute all GSUB stages, then read final glyph metrics and project the
/// independent GPOS scalar masks through final provenance. Attachment state
/// is shared across GPOS stages. No intermediate GPOS or script reordering.
pub fn execute_dual_stage_joint_shape(
    gsub:&CompiledGsubProgram<'_>,gpos:&CompiledGposProgram<'_>,
    run:&SourceRun,metrics:&FontMetrics<'_>,choices:&[GsubAlternateSelection],
    masks:&ScalarFeatureMasks,specs:&[ShapeStageSpec],flow:GposHorizontalFlow,
    limits:JointShapeLimits,stages:JointStageLimits,
    ligatures:Option<(&Gdef,JointLigatureLimits)>,position:JointPositionStages<'_>,
)->Result<DualStageShapeResult,Error>{
    let (staged,schedule)=execute_staged_joint_shape_inner(gsub,gpos,run,metrics,choices,
        masks,specs,flow,limits,stages,ligatures,Some(position))?;
    Ok(DualStageShapeResult{staged,positioning_schedule:schedule.ok_or(Error::Invalid("joint positioning schedule"))?})
}
/// Explicit per-table feature IDs from the selected base plan. Scalar
/// overrides and work limits are separate even when numeric IDs coincide.
#[derive(Debug,Clone,Copy)]
pub struct FaceStageRequest<'a>{
    pub specs:&'a [ShapeStageSpec],
    pub overrides:&'a [FeatureMaskOverride],
    pub masks:FeatureMaskLimits,
    pub stages:JointStageLimits,
}
#[derive(Debug)]
pub struct DualStageFaceShapeResult{
    pub source:SourceRun,
    pub substitution_plan:GsubPlan,
    pub positioning_plan:GposPlan,
    pub units_per_em:u16,
    pub shaped:DualStageShapeResult,
}
/// Build both programs, both scalar mask namespaces and metrics from the
/// same immutable face. No implicit feature enabling or fallback.
pub fn shape_font_face_dual_stage(
    face:&FontFace<'_>,text:&str,o:FaceShapeOptions<'_>,l:FaceShapeLimits,
    substitution:FaceStageRequest<'_>,positioning:FaceStageRequest<'_>,
    ligatures:Option<JointLigatureLimits>,
)->Result<DualStageFaceShapeResult,Error>{
    let (source,substitution_plan,positioning_plan,units_per_em,shaped)=
        shape_font_face_execute(face,text,o,l,ligatures,|gs,gp,source,metrics,gd|{
            let sm=ScalarFeatureMasks::build(gs.validated_plan().ok_or(Error::Invalid("joint GSUB plan"))?,
                source.scalars().len(),substitution.overrides,substitution.masks)?;
            let pm=GposScalarFeatureMasks::build(gp.validated_plan().ok_or(Error::Invalid("joint GPOS plan"))?,
                source.scalars().len(),positioning.overrides,positioning.masks)?;
            let traced=match ligatures{
                Some(ll)=>Some((gd.ok_or(Error::Unsupported("face shape missing GDEF"))?,ll)),
                None=>None,
            };
            execute_dual_stage_joint_shape(gs,gp,source,metrics,o.alternates,&sm,substitution.specs,
                o.flow,l.joint,substitution.stages,traced,JointPositionStages{
                    masks:&pm,specs:positioning.specs,limits:positioning.stages})
        })?;
    Ok(DualStageFaceShapeResult{source,substitution_plan,positioning_plan,units_per_em,shaped})
}

/// Basic Arabic four-form result with exact original scalar decisions.
#[derive(Debug)]
pub struct ArabicFaceShapeResult{
    pub joining:Vec<JoiningScalar>,
    pub face:DualStageFaceShapeResult,
}
/// Explicit caller-selected features from the same immutable face.
/// All selected GPOS features use a single independently masked stage.
/// No bidi, normalization, script segmentation or complete Arabic profile.
pub fn shape_font_face_arabic_forms(face:&FontFace<'_>,text:&str,o:FaceShapeOptions<'_>,
    l:FaceShapeLimits,data:&UnicodeJoiningTypes,forms:ArabicFormLimits,
    positioning_masks:FeatureMaskLimits,positioning_stages:JointStageLimits,
    ligatures:Option<JointLigatureLimits>)->Result<ArabicFaceShapeResult,Error>{
    shape_font_face_arabic_forms_inner(face,text,o,l,data,forms,positioning_masks,positioning_stages,ligatures,None)
}
/// Same Arabic joining analysis, with an explicit independent GPOS feature
/// partition and scalar overrides. GPOS never inherits Arabic GSUB bits.
/// Attachment state is retained across positioning stages by the joint core.
pub fn shape_font_face_arabic_forms_staged(face:&FontFace<'_>,text:&str,o:FaceShapeOptions<'_>,
    l:FaceShapeLimits,data:&UnicodeJoiningTypes,forms:ArabicFormLimits,
    positioning:FaceStageRequest<'_>,ligatures:Option<JointLigatureLimits>)->Result<ArabicFaceShapeResult,Error>{
    shape_font_face_arabic_forms_inner(face,text,o,l,data,forms,positioning.masks,positioning.stages,
        ligatures,Some(positioning))
}
fn shape_font_face_arabic_forms_inner(face:&FontFace<'_>,text:&str,o:FaceShapeOptions<'_>,
    l:FaceShapeLimits,data:&UnicodeJoiningTypes,forms:ArabicFormLimits,
    positioning_masks:FeatureMaskLimits,positioning_stages:JointStageLimits,
    ligatures:Option<JointLigatureLimits>,positioning:Option<FaceStageRequest<'_>>)->Result<ArabicFaceShapeResult,Error>{
    if o.script!=*b"arab"{return Err(Error::Unsupported("Arabic form script"));}
    let (source,substitution_plan,positioning_plan,units_per_em,(joining,shaped))=
        shape_font_face_execute(face,text,o,l,ligatures,|gs,gp,source,metrics,gd|{
            let sb=face.table(*b"GSUB").ok_or(Error::Unsupported("face shape missing GSUB"))?;
            let layout=parse_gsub_layout(sb,l.substitution_program.compile.layout)?;
            let f=build_arabic_form_plan(&layout,gs,source,text,data,forms)?;
            let pp=gp.validated_plan().ok_or(Error::Invalid("joint GPOS plan"))?;
            let overrides=positioning.map_or(&[][..],|p|p.overrides);
            let pm=GposScalarFeatureMasks::build(pp,source.scalars().len(),overrides,positioning_masks)?;
            let default_specs=if pp.features.is_empty(){vec![]}else{vec![ShapeStageSpec{features:pp.features.clone()}]};
            let specs=positioning.map_or(default_specs.as_slice(),|p|p.specs);
            let traced=match ligatures{
                Some(ll)=>Some((gd.ok_or(Error::Unsupported("face shape missing GDEF"))?,ll)),
                None=>None,
            };
            let shaped=execute_dual_stage_joint_shape(gs,gp,source,metrics,o.alternates,&f.masks,&f.specs,
                o.flow,l.joint,forms.stages,traced,JointPositionStages{masks:&pm,specs,limits:positioning_stages})?;
            Ok((f.joining,shaped))
        })?;
    Ok(ArabicFaceShapeResult{joining,face:DualStageFaceShapeResult{source,substitution_plan,positioning_plan,units_per_em,shaped}})
}

/// Restricted Indic joint result. GSUB counters and trace describe the
/// logical substitution stage; staged.shaped.substitution glyphs and
/// glyph_masks are aligned to the final reordered physical occurrences.
/// logical_glyphs retains the actual pre-reorder GSUB output.
#[derive(Debug)]
pub struct IndicJointShapeResult{
    pub logical_glyphs:Vec<u16>,
    pub reorder:IndicGlyphReorderResult,
    pub shaped:DualStageShapeResult,
}
#[derive(Debug,Clone,Copy)]
pub struct IndicJointRequest<'a>{
    pub text:&'a str,pub properties:&'a IndicProperties,
    pub scripts:&'a UnicodeScriptProperties,pub reorder:IndicGlyphReorderLimits,
}
/// Explicit logical GSUB stages, restricted prebase permutation, then
/// independently masked GPOS. This is an opt-in pipeline, not the full
/// dev2 feature schedule. Caller is responsible for feature suitability
/// and same-face identity. Complex clusters remain unsupported.
pub fn execute_indic_joint_shape(
    gsub:&CompiledGsubProgram<'_>,gpos:&CompiledGposProgram<'_>,
    run:&SourceRun,metrics:&FontMetrics<'_>,choices:&[GsubAlternateSelection],
    masks:&ScalarFeatureMasks,specs:&[ShapeStageSpec],flow:GposHorizontalFlow,
    limits:JointShapeLimits,stages:JointStageLimits,
    ligatures:Option<(&Gdef,JointLigatureLimits)>,position:JointPositionStages<'_>,
    indic:IndicJointRequest<'_>,
)->Result<IndicJointShapeResult,Error>{
    let sl=joint_preflight(gsub,gpos,run,metrics,limits,ligatures)?;
    let (schedule,result,blocked_inputs,trace)=if let Some((_,l))=ligatures{
        execute_staged_gsub_with_ligature_trace(gsub,run,choices,masks,specs,stages.schedule,
            sl,limits.provenance,stages.max_mask_work,l.trace)?
    }else{
        execute_staged_gsub_traced(gsub,run,choices,masks,specs,stages.schedule,
            sl,limits.provenance,stages.max_mask_work)?
    };
    let MaskedGsubResult{mut execution,mut provenance,glyph_masks,skipped_roots,mask_work}=result;
    let n=provenance.glyphs().len();
    if execution.expansion.execution.glyphs.len()!=n||glyph_masks.len()!=n||
        provenance.glyphs().iter().zip(&execution.expansion.execution.glyphs).any(|(g,id)|g.glyph_id!=*id){
        return Err(Error::Invalid("Indic joint logical alignment"));
    }
    let reorder=reorder_devanagari_glyphs(indic.text,run,&mut provenance,indic.properties,indic.scripts,indic.reorder)?;
    let projection_cost=n.checked_add(provenance.reference_count()).ok_or(Error::Limit("Indic joint mask work"))?;
    let left=stages.max_mask_work.checked_sub(mask_work).ok_or(Error::Limit("Indic joint mask work"))?;
    let final_masks=masks.project(&provenance,left)?;
    let mask_work=mask_work.checked_add(projection_cost).ok_or(Error::Limit("Indic joint mask work"))?;
    let mut ids=Vec::new();reserve(&mut ids,n)?;
    for (i,&old) in reorder.order.iter().enumerate(){
        if final_masks[i]!=glyph_masks[old]{return Err(Error::Invalid("Indic joint mask alignment"));}
        ids.push(provenance.glyphs()[i].glyph_id);
    }
    let logical_glyphs=std::mem::replace(&mut execution.expansion.execution.glyphs,ids);
    let (shaped,positioning_schedule)=finish_joint_shape_inner(gpos,metrics,execution,provenance,
        flow,limits,ligatures,Some(position))?;
    let staged=StagedJointShapeResult{shaped,schedule,trace,glyph_masks:final_masks,skipped_roots,blocked_inputs,mask_work};
    Ok(IndicJointShapeResult{logical_glyphs,reorder,shaped:DualStageShapeResult{staged,
        positioning_schedule:positioning_schedule.ok_or(Error::Invalid("Indic joint positioning schedule"))?}})
}
#[derive(Debug)]
pub struct IndicFaceShapeResult{
    pub source:SourceRun,pub substitution_plan:GsubPlan,pub positioning_plan:GposPlan,
    pub units_per_em:u16,pub shaped:IndicJointShapeResult,
}
/// Same-face restricted Indic pipeline with explicit per-table stages.
/// Accepts only Devanagari script tags, not a generic Indic shaper.
/// No implicit pre-GSUB feature selection or final font-specific matra
/// positioning is claimed. The caller must select suitable features.
pub fn shape_font_face_indic_simple(
    face:&FontFace<'_>,o:FaceShapeOptions<'_>,l:FaceShapeLimits,
    substitution:FaceStageRequest<'_>,positioning:FaceStageRequest<'_>,
    ligatures:Option<JointLigatureLimits>,indic:IndicJointRequest<'_>,
)->Result<IndicFaceShapeResult,Error>{
    if !matches!(&o.script,b"deva"|b"dev2"){return Err(Error::Unsupported("Indic joint script"));}
    let (source,substitution_plan,positioning_plan,units_per_em,shaped)=
        shape_font_face_execute(face,indic.text,o,l,ligatures,|gs,gp,source,metrics,gd|{
            let sm=ScalarFeatureMasks::build(gs.validated_plan().ok_or(Error::Invalid("Indic joint GSUB plan"))?,
                source.scalars().len(),substitution.overrides,substitution.masks)?;
            let pm=GposScalarFeatureMasks::build(gp.validated_plan().ok_or(Error::Invalid("Indic joint GPOS plan"))?,
                source.scalars().len(),positioning.overrides,positioning.masks)?;
            let traced=match ligatures{
                Some(ll)=>Some((gd.ok_or(Error::Unsupported("face shape missing GDEF"))?,ll)),
                None=>None,
            };
            execute_indic_joint_shape(gs,gp,source,metrics,o.alternates,&sm,substitution.specs,o.flow,l.joint,
                substitution.stages,traced,JointPositionStages{masks:&pm,specs:positioning.specs,limits:positioning.stages},indic)
        })?;
    Ok(IndicFaceShapeResult{source,substitution_plan,positioning_plan,units_per_em,shaped})
}


/// Explicit after-base policy for one bare Devanagari Reph cluster.
/// Probe and positioning run once; no implicit full Indic schedule.
#[derive(Debug)]
pub struct RephJointShapeResult{
    pub logical_glyphs:Vec<u16>,
    pub placement:IndicRephPlacement,
    pub glyph_masks:Vec<u64>,
    pub shaped:JointShapeResult,
    pub positioning_schedule:ShapeStageSchedule,
}
pub fn execute_isolated_reph_joint(
    layout:&GsubLayout,gs:&CompiledGsubProgram<'_>,gp:&CompiledGposProgram<'_>,
    run:&SourceRun,metrics:&FontMetrics<'_>,indic:IndicJointRequest<'_>,
    flow:GposHorizontalFlow,limits:JointShapeLimits,mut probe:IndicProbeLimits,
    position:JointPositionStages<'_>,
)->Result<RephJointShapeResult,Error>{
    // Joint caps apply before the probe; joint budgets are authoritative.
    probe.gsub=joint_preflight(gs,gp,run,metrics,limits,None)?;
    probe.provenance=limits.provenance;
    let (x,placement)=plan_isolated_reph_after_base(layout,gs,run,indic.text,
        indic.properties,indic.scripts,probe)?;
    let MaskedGsubResult{mut execution,mut provenance,glyph_masks,mask_work,..}=x.result;
    provenance.reorder(&placement.order)?;
    let left=probe.stages.max_mask_work.checked_sub(mask_work)
        .ok_or(Error::Limit("Reph joint mask work"))?;
    let final_masks=x.masks.project(&provenance,left)?;
    let mut ids=Vec::new();reserve(&mut ids,2)?;
    for (i,&old) in placement.order.iter().enumerate(){
        if final_masks[i]!=glyph_masks[old]{return Err(Error::Invalid("Reph joint mask alignment"));}
        ids.push(provenance.glyphs()[i].glyph_id);
    }
    let logical_glyphs=std::mem::replace(&mut execution.expansion.execution.glyphs,ids);
    let (shaped,schedule)=finish_joint_shape_inner(gp,metrics,execution,provenance,flow,limits,None,Some(position))?;
    Ok(RephJointShapeResult{logical_glyphs,placement,glyph_masks:final_masks,shaped,
        positioning_schedule:schedule.ok_or(Error::Invalid("Reph joint positioning schedule"))?})
}
#[derive(Debug)]
pub struct RephFaceShapeResult{
    pub source:SourceRun,pub substitution_plan:GsubPlan,pub positioning_plan:GposPlan,
    pub units_per_em:u16,pub shaped:RephJointShapeResult,
}
/// Same-face wrapper with explicit isolated rphf and caller-selected GPOS.
/// After-base is a product policy, not a font-confirmed final placement.
pub fn shape_font_face_isolated_reph_after_base(
    face:&FontFace<'_>,o:FaceShapeOptions<'_>,l:FaceShapeLimits,
    positioning:FaceStageRequest<'_>,indic:IndicJointRequest<'_>,probe:IndicProbeLimits,
)->Result<RephFaceShapeResult,Error>{
    if !matches!(&o.script,b"deva"|b"dev2")||o.substitution_tags!=&[*b"rphf"]||
        !o.alternates.is_empty(){return Err(Error::Unsupported("Reph joint feature scope"));}
    let (source,substitution_plan,positioning_plan,units_per_em,shaped)=
        shape_font_face_execute(face,indic.text,o,l,None,|gs,gp,run,metrics,_|{
            let sb=face.table(*b"GSUB").ok_or(Error::Unsupported("face shape missing GSUB"))?;
            let layout=parse_gsub_layout(sb,l.substitution_program.compile.layout)?;
            let pm=GposScalarFeatureMasks::build(gp.validated_plan().ok_or(Error::Invalid("Reph joint GPOS plan"))?,
                run.scalars().len(),positioning.overrides,positioning.masks)?;
            execute_isolated_reph_joint(&layout,gs,gp,run,metrics,indic,o.flow,l.joint,probe,
                JointPositionStages{masks:&pm,specs:positioning.specs,limits:positioning.stages})
        })?;
    Ok(RephFaceShapeResult{source,substitution_plan,positioning_plan,units_per_em,shaped})
}


/// Isolated bare consonant + virama + consonant Half contraction.
/// Preserve logical occurrence order; no implicit complex Indic shaping.
pub fn execute_isolated_half_joint(
    layout:&GsubLayout,gs:&CompiledGsubProgram<'_>,gp:&CompiledGposProgram<'_>,
    run:&SourceRun,metrics:&FontMetrics<'_>,indic:IndicJointRequest<'_>,
    flow:GposHorizontalFlow,limits:JointShapeLimits,mut probe:IndicProbeLimits,
    position:JointPositionStages<'_>,
)->Result<JointShapeResult,Error>{
    probe.gsub=joint_preflight(gs,gp,run,metrics,limits,None)?;
    probe.provenance=limits.provenance;
    if run.scalars().len()!=3{return Err(Error::Unsupported("Indic half joint scope"));}
    let x=probe_devanagari_feature(layout,gs,run,indic.text,indic.properties,indic.scripts,
        IndicProbeKind::Half,0,probe)?;
    let c=x.candidate;
    if (c.scalar_start,c.scalar_end,c.base_candidate)!=(0,2,2)||
        x.evidence!=IndicFeatureEvidence::WholeRangeContraction{
        return Err(Error::Unsupported("Indic half joint contraction"));
    }
    let MaskedGsubResult{execution,provenance,..}=x.result;
    let g=provenance.glyphs();
    if g.len()!=2||g[0].sources()!=[0,1]||g[1].sources()!=[2]||
        g[1].glyph_id!=run.glyphs()[2].glyph_id{
        return Err(Error::Invalid("Indic half joint provenance"));
    }
    Ok(finish_joint_shape_inner(gp,metrics,execution,provenance,flow,limits,None,Some(position))?.0)
}
/// Same-face isolated half feature with independent explicit GPOS stages.
pub fn shape_font_face_isolated_half(
    face:&FontFace<'_>,o:FaceShapeOptions<'_>,l:FaceShapeLimits,
    positioning:FaceStageRequest<'_>,indic:IndicJointRequest<'_>,probe:IndicProbeLimits,
)->Result<FaceShapeResult,Error>{
    if !matches!(&o.script,b"deva"|b"dev2")||o.substitution_tags!=&[*b"half"]||
        !o.alternates.is_empty(){return Err(Error::Unsupported("Half joint feature scope"));}
    let (source,substitution_plan,positioning_plan,units_per_em,shaped)=
        shape_font_face_execute(face,indic.text,o,l,None,|gs,gp,run,metrics,_|{
            let sb=face.table(*b"GSUB").ok_or(Error::Unsupported("face shape missing GSUB"))?;
            let layout=parse_gsub_layout(sb,l.substitution_program.compile.layout)?;
            let pm=GposScalarFeatureMasks::build(gp.validated_plan().ok_or(Error::Invalid("Half joint GPOS plan"))?,
                run.scalars().len(),positioning.overrides,positioning.masks)?;
            execute_isolated_half_joint(&layout,gs,gp,run,metrics,indic,o.flow,l.joint,probe,
                JointPositionStages{masks:&pm,specs:positioning.specs,limits:positioning.stages})
        })?;
    Ok(FaceShapeResult{source,substitution_plan,positioning_plan,units_per_em,shaped})
}


/// Bare multi-Half chain: one bounded GSUB pass, exact source partition,
/// final metrics and independently masked GPOS. No implicit script schedule.
pub fn execute_half_chain_joint(
    layout:&GsubLayout,gs:&CompiledGsubProgram<'_>,gp:&CompiledGposProgram<'_>,
    run:&SourceRun,metrics:&FontMetrics<'_>,indic:IndicJointRequest<'_>,
    flow:GposHorizontalFlow,limits:JointShapeLimits,mut probe:IndicProbeLimits,
    position:JointPositionStages<'_>,
)->Result<JointShapeResult,Error>{
    probe.gsub=joint_preflight(gs,gp,run,metrics,limits,None)?;
    probe.provenance=limits.provenance;
    let MaskedGsubResult{execution,provenance,..}=probe_devanagari_half_chain(
        layout,gs,run,indic.text,indic.properties,indic.scripts,probe)?;
    Ok(finish_joint_shape_inner(gp,metrics,execution,provenance,flow,limits,None,Some(position))?.0)
}
/// Same-face native Half chain entry, explicit GPOS feature stages.
pub fn shape_font_face_half_chain(
    face:&FontFace<'_>,o:FaceShapeOptions<'_>,l:FaceShapeLimits,
    positioning:FaceStageRequest<'_>,indic:IndicJointRequest<'_>,probe:IndicProbeLimits,
)->Result<FaceShapeResult,Error>{
    if !matches!(&o.script,b"deva"|b"dev2")||o.substitution_tags!=&[*b"half"]||
        !o.alternates.is_empty(){return Err(Error::Unsupported("Half chain joint feature scope"));}
    let (source,substitution_plan,positioning_plan,units_per_em,shaped)=
        shape_font_face_execute(face,indic.text,o,l,None,|gs,gp,run,metrics,_|{
            let sb=face.table(*b"GSUB").ok_or(Error::Unsupported("face shape missing GSUB"))?;
            let layout=parse_gsub_layout(sb,l.substitution_program.compile.layout)?;
            let pm=GposScalarFeatureMasks::build(gp.validated_plan().ok_or(Error::Invalid("Half chain GPOS plan"))?,
                run.scalars().len(),positioning.overrides,positioning.masks)?;
            execute_half_chain_joint(&layout,gs,gp,run,metrics,indic,o.flow,l.joint,probe,
                JointPositionStages{masks:&pm,specs:positioning.specs,limits:positioning.stages})
        })?;
    Ok(FaceShapeResult{source,substitution_plan,positioning_plan,units_per_em,shaped})
}


/// Explicit mixed-chain after-base policy, not general Indic placement.
/// Move the first contracted Reph occurrence to the end, keeping the
/// Half chain and base order. Positioning masks project from provenance.
pub fn execute_mixed_chain_joint(
    layout:&GsubLayout,gs:&CompiledGsubProgram<'_>,gp:&CompiledGposProgram<'_>,
    run:&SourceRun,metrics:&FontMetrics<'_>,indic:IndicJointRequest<'_>,
    flow:GposHorizontalFlow,limits:JointShapeLimits,mut probe:IndicProbeLimits,
    position:JointPositionStages<'_>,
)->Result<RephJointShapeResult,Error>{
    probe.gsub=joint_preflight(gs,gp,run,metrics,limits,None)?;
    probe.provenance=limits.provenance;
    let MaskedGsubResult{mut execution,mut provenance,glyph_masks,mask_work,..}=
        probe_devanagari_mixed_chain(layout,gs,run,indic.text,indic.properties,indic.scripts,probe)?;
    let n=provenance.glyphs().len();
    if n<3||glyph_masks.len()!=n||execution.expansion.execution.glyphs.len()!=n||
        provenance.glyphs().iter().zip(&execution.expansion.execution.glyphs).any(|(g,id)|g.glyph_id!=*id){
        return Err(Error::Invalid("Mixed joint logical alignment"));
    }
    // Charge the linear mask permutation against remaining projection work.
    let cost=n.checked_add(provenance.reference_count()).ok_or(Error::Limit("Mixed joint mask work"))?;
    let left=probe.stages.max_mask_work.checked_sub(mask_work).ok_or(Error::Limit("Mixed joint mask work"))?;
    if cost>left{return Err(Error::Limit("Mixed joint mask work"));}
    let mut order=Vec::new();reserve(&mut order,n)?;order.extend(1..n);order.push(0);
    let mut inverse=Vec::new();reserve(&mut inverse,n)?;inverse.resize(n,0);
    for (i,&old) in order.iter().enumerate(){inverse[old]=i;}
    let mut final_masks=Vec::new();reserve(&mut final_masks,n)?;
    for &old in &order{final_masks.push(glyph_masks[old]);}
    provenance.reorder(&order)?;
    let mut ids=Vec::new();reserve(&mut ids,n)?;
    for g in provenance.glyphs(){ids.push(g.glyph_id);}
    let logical_glyphs=std::mem::replace(&mut execution.expansion.execution.glyphs,ids);
    let placement=IndicRephPlacement{reph_glyph:0,base_glyph:n-1,order,inverse};
    let (shaped,schedule)=finish_joint_shape_inner(gp,metrics,execution,provenance,flow,limits,None,Some(position))?;
    Ok(RephJointShapeResult{logical_glyphs,placement,glyph_masks:final_masks,shaped,
        positioning_schedule:schedule.ok_or(Error::Invalid("Mixed joint positioning schedule"))?})
}
/// Same-face mixed Reph/Half entry with explicit after-base placement.
pub fn shape_font_face_mixed_chain_after_base(
    face:&FontFace<'_>,o:FaceShapeOptions<'_>,l:FaceShapeLimits,
    positioning:FaceStageRequest<'_>,indic:IndicJointRequest<'_>,probe:IndicProbeLimits,
)->Result<RephFaceShapeResult,Error>{
    if !matches!(&o.script,b"deva"|b"dev2")||o.substitution_tags.len()!=2||
        !o.substitution_tags.contains(b"rphf")||!o.substitution_tags.contains(b"half")||
        !o.alternates.is_empty(){return Err(Error::Unsupported("Mixed joint feature scope"));}
    let (source,substitution_plan,positioning_plan,units_per_em,shaped)=
        shape_font_face_execute(face,indic.text,o,l,None,|gs,gp,run,metrics,_|{
            let sb=face.table(*b"GSUB").ok_or(Error::Unsupported("face shape missing GSUB"))?;
            let layout=parse_gsub_layout(sb,l.substitution_program.compile.layout)?;
            let pm=GposScalarFeatureMasks::build(gp.validated_plan().ok_or(Error::Invalid("Mixed joint GPOS plan"))?,
                run.scalars().len(),positioning.overrides,positioning.masks)?;
            execute_mixed_chain_joint(&layout,gs,gp,run,metrics,indic,o.flow,l.joint,probe,
                JointPositionStages{masks:&pm,specs:positioning.specs,limits:positioning.stages})
        })?;
    Ok(RephFaceShapeResult{source,substitution_plan,positioning_plan,units_per_em,shaped})
}


/// Explicit nominal matra-first and Reph-last occurrence policy.
/// Not a contextual matra variant selector or full Indic schedule.
pub fn execute_mixed_matra_joint(
    layout:&GsubLayout,gs:&CompiledGsubProgram<'_>,gp:&CompiledGposProgram<'_>,
    run:&SourceRun,metrics:&FontMetrics<'_>,indic:IndicJointRequest<'_>,
    flow:GposHorizontalFlow,limits:JointShapeLimits,mut probe:IndicProbeLimits,
    position:JointPositionStages<'_>,
)->Result<RephJointShapeResult,Error>{
    probe.gsub=joint_preflight(gs,gp,run,metrics,limits,None)?;
    probe.provenance=limits.provenance;
    let MaskedGsubResult{mut execution,mut provenance,glyph_masks,mask_work,..}=
        probe_devanagari_mixed_prebase_matra(layout,gs,run,indic.text,indic.properties,indic.scripts,probe)?;
    let n=provenance.glyphs().len();
    if n<4||glyph_masks.len()!=n||execution.expansion.execution.glyphs.len()!=n||
        provenance.glyphs().iter().zip(&execution.expansion.execution.glyphs).any(|(g,id)|g.glyph_id!=*id){
        return Err(Error::Invalid("Mixed matra joint logical alignment"));
    }
    // Charge the linear mask permutation against remaining projection work.
    let cost=n.checked_add(provenance.reference_count()).ok_or(Error::Limit("Mixed matra joint mask work"))?;
    let left=probe.stages.max_mask_work.checked_sub(mask_work).ok_or(Error::Limit("Mixed matra joint mask work"))?;
    if cost>left{return Err(Error::Limit("Mixed matra joint mask work"));}
    let mut order=Vec::new();reserve(&mut order,n)?;order.push(n-1);order.extend(1..n-1);order.push(0);
    let mut inverse=Vec::new();reserve(&mut inverse,n)?;inverse.resize(n,0);
    for (i,&old) in order.iter().enumerate(){inverse[old]=i;}
    let mut final_masks=Vec::new();reserve(&mut final_masks,n)?;
    for &old in &order{final_masks.push(glyph_masks[old]);}
    provenance.reorder(&order)?;
    let mut ids=Vec::new();reserve(&mut ids,n)?;
    for g in provenance.glyphs(){ids.push(g.glyph_id);}
    let logical_glyphs=std::mem::replace(&mut execution.expansion.execution.glyphs,ids);
    let placement=IndicRephPlacement{reph_glyph:0,base_glyph:n-2,order,inverse};
    let (shaped,schedule)=finish_joint_shape_inner(gp,metrics,execution,provenance,flow,limits,None,Some(position))?;
    Ok(RephJointShapeResult{logical_glyphs,placement,glyph_masks:final_masks,shaped,
        positioning_schedule:schedule.ok_or(Error::Invalid("Mixed matra joint positioning schedule"))?})
}
/// Same-face mixed Reph/Half with nominal prebase matra and explicit after-base Reph.
pub fn shape_font_face_mixed_prebase_matra(
    face:&FontFace<'_>,o:FaceShapeOptions<'_>,l:FaceShapeLimits,
    positioning:FaceStageRequest<'_>,indic:IndicJointRequest<'_>,probe:IndicProbeLimits,
)->Result<RephFaceShapeResult,Error>{
    if !matches!(&o.script,b"deva"|b"dev2")||o.substitution_tags.len()!=2||
        !o.substitution_tags.contains(b"rphf")||!o.substitution_tags.contains(b"half")||
        !o.alternates.is_empty(){return Err(Error::Unsupported("Mixed joint feature scope"));}
    let (source,substitution_plan,positioning_plan,units_per_em,shaped)=
        shape_font_face_execute(face,indic.text,o,l,None,|gs,gp,run,metrics,_|{
            let sb=face.table(*b"GSUB").ok_or(Error::Unsupported("face shape missing GSUB"))?;
            let layout=parse_gsub_layout(sb,l.substitution_program.compile.layout)?;
            let pm=GposScalarFeatureMasks::build(gp.validated_plan().ok_or(Error::Invalid("Mixed joint GPOS plan"))?,
                run.scalars().len(),positioning.overrides,positioning.masks)?;
            execute_mixed_matra_joint(&layout,gs,gp,run,metrics,indic,o.flow,l.joint,probe,
                JointPositionStages{masks:&pm,specs:positioning.specs,limits:positioning.stages})
        })?;
    Ok(RephFaceShapeResult{source,substitution_plan,positioning_plan,units_per_em,shaped})
}


/// Opt-in post-reorder pres variant before metrics and GPOS.
/// Separate bounded variant execution; preserves singleton matra provenance.
pub fn execute_mixed_matra_variant_joint(
    layout:&GsubLayout,gs:&CompiledGsubProgram<'_>,gp:&CompiledGposProgram<'_>,
    run:&SourceRun,metrics:&FontMetrics<'_>,indic:IndicJointRequest<'_>,
    flow:GposHorizontalFlow,limits:JointShapeLimits,probe:IndicProbeLimits,
    position:JointPositionStages<'_>,variant:&CompiledGsubProgram<'_>,variant_limits:GsubProgramExecLimits,
)->Result<RephJointShapeResult,Error>{
    execute_mixed_matra_variant_joint_inner(layout,gs,gp,run,metrics,indic,flow,limits,probe,position,variant,variant_limits,None,None)
}
fn execute_mixed_matra_variant_joint_inner(
    layout:&GsubLayout,gs:&CompiledGsubProgram<'_>,gp:&CompiledGposProgram<'_>,
    run:&SourceRun,metrics:&FontMetrics<'_>,indic:IndicJointRequest<'_>,
    flow:GposHorizontalFlow,limits:JointShapeLimits,mut probe:IndicProbeLimits,
    position:JointPositionStages<'_>,variant:&CompiledGsubProgram<'_>,variant_limits:GsubProgramExecLimits, abvs:Option<&CompiledGsubProgram<'_>>, ligatures:Option<(&Gdef,JointLigatureLimits)>,
)->Result<RephJointShapeResult,Error>{
    probe.gsub=joint_preflight(gs,gp,run,metrics,limits,ligatures)?;
    probe.provenance=limits.provenance;
    let MaskedGsubResult{mut execution,mut provenance,glyph_masks,mask_work,..}=
        if let Some((_,l))=ligatures{
            probe_devanagari_mixed_prebase_matra_with_ligature_trace(layout,gs,run,indic.text,indic.properties,indic.scripts,probe,l.trace)?
        }else{probe_devanagari_mixed_prebase_matra(layout,gs,run,indic.text,indic.properties,indic.scripts,probe)?};
    let n=provenance.glyphs().len();
    if n<4||glyph_masks.len()!=n||execution.expansion.execution.glyphs.len()!=n||
        provenance.glyphs().iter().zip(&execution.expansion.execution.glyphs).any(|(g,id)|g.glyph_id!=*id){
        return Err(Error::Invalid("Mixed matra joint logical alignment"));
    }
    // Charge the linear mask permutation against remaining projection work.
    let cost=n.checked_add(provenance.reference_count()).ok_or(Error::Limit("Mixed matra joint mask work"))?;
    let left=probe.stages.max_mask_work.checked_sub(mask_work).ok_or(Error::Limit("Mixed matra joint mask work"))?;
    if cost>left{return Err(Error::Limit("Mixed matra joint mask work"));}
    let mut order=Vec::new();reserve(&mut order,n)?;order.push(n-1);order.extend(1..n-1);order.push(0);
    let mut inverse=Vec::new();reserve(&mut inverse,n)?;inverse.resize(n,0);
    for (i,&old) in order.iter().enumerate(){inverse[old]=i;}
    let mut final_masks=Vec::new();reserve(&mut final_masks,n)?;
    for &old in &order{final_masks.push(glyph_masks[old]);}
    provenance.reorder(&order)?;
    let mut ids=Vec::new();reserve(&mut ids,n)?;
    for g in provenance.glyphs(){ids.push(g.glyph_id);}
    let logical_glyphs=std::mem::replace(&mut execution.expansion.execution.glyphs,ids);
    // Separate explicit budget for the optional pres stage. The underlying
    // contraction statistics describe the earlier rphf/half stage only.
    if variant.glyph_count()!=gs.glyph_count(){return Err(Error::Invalid("Matra variant glyph domain"));}
    let nominal=execution.expansion.execution.glyphs[0];
    let selected=probe_prebase_matra_variant(layout,variant,&execution.expansion.execution.glyphs,variant_limits)?;
    if selected!=nominal{
        provenance.expand(0,&[selected])?;
        execution.expansion.execution.glyphs[0]=selected;
    }
    if let Some(abvs)=abvs{
        if abvs.glyph_count()!=gs.glyph_count(){return Err(Error::Invalid("Reph variant glyph domain"));}
        let plan=abvs.validated_plan().ok_or(Error::Invalid("Reph variant plan"))?;
        if !matches!(&plan.script,b"dev2"|b"deva")||plan.features.is_empty()||!plan.unavailable_tags.is_empty(){
            return Err(Error::Unsupported("Reph variant scope"));
        }
        for &id in &plan.features{
            if layout.features.get(id as usize).ok_or(Error::Invalid("Reph variant feature index"))?.tag!=*b"abvs"{
                return Err(Error::Unsupported("Reph variant unrelated feature"));
            }
        }
        let before=&execution.expansion.execution.glyphs;
        let out=execute_gsub_program(abvs,before,&[],variant_limits)?;
        let after=&out.expansion.execution.glyphs;
        if out.ligatures!=0||out.removed_glyphs!=0||out.expansion.multiple_matches!=0||
            out.expansion.inserted_glyphs!=0||after.len()!=n||after[1..n-1]!=before[1..n-1]{
            return Err(Error::Unsupported("Reph variant nonlocal or structural edit"));
        }
        for i in [0,n-1]{
            if after[i]!=before[i]{provenance.expand(i,&[after[i]])?;}
        }
        execution.expansion.execution.glyphs=after.clone();
    }
    let placement=IndicRephPlacement{reph_glyph:0,base_glyph:n-2,order,inverse};
    let (shaped,schedule)=finish_joint_shape_mapped(gp,metrics,execution,provenance,flow,limits,ligatures,Some(position),ligatures.is_some())?;
    Ok(RephJointShapeResult{logical_glyphs,placement,glyph_masks:final_masks,shaped,
        positioning_schedule:schedule.ok_or(Error::Invalid("Mixed matra joint positioning schedule"))?})
}
/// Same-face opt-in pres variant after explicit mixed matra reordering.
pub fn shape_font_face_mixed_matra_variant(
    face:&FontFace<'_>,o:FaceShapeOptions<'_>,l:FaceShapeLimits,
    positioning:FaceStageRequest<'_>,indic:IndicJointRequest<'_>,probe:IndicProbeLimits,variant_limits:GsubProgramExecLimits,
)->Result<RephFaceShapeResult,Error>{
    if !matches!(&o.script,b"deva"|b"dev2")||o.substitution_tags.len()!=2||
        !o.substitution_tags.contains(b"rphf")||!o.substitution_tags.contains(b"half")||
        !o.alternates.is_empty(){return Err(Error::Unsupported("Mixed joint feature scope"));}
    let (source,substitution_plan,positioning_plan,units_per_em,shaped)=
        shape_font_face_execute(face,indic.text,o,l,None,|gs,gp,run,metrics,gd|{
            let sb=face.table(*b"GSUB").ok_or(Error::Unsupported("face shape missing GSUB"))?;
            let layout=parse_gsub_layout(sb,l.substitution_program.compile.layout)?;
            let pm=GposScalarFeatureMasks::build(gp.validated_plan().ok_or(Error::Invalid("Mixed joint GPOS plan"))?,
                run.scalars().len(),positioning.overrides,positioning.masks)?;
            let vp=build_gsub_base_plan(&layout,o.script,o.language,&[*b"pres"],l.substitution_plan)?
                .ok_or(Error::Unsupported("Matra variant language"))?;
            if vp.script!=o.script{return Err(Error::Unsupported("Matra variant script fallback"));}
            let variant=compile_gsub_plan_program(sb,&vp,gs.glyph_count(),gd,l.substitution_program)?;
            execute_mixed_matra_variant_joint(&layout,gs,gp,run,metrics,indic,o.flow,l.joint,probe,
                JointPositionStages{masks:&pm,specs:positioning.specs,limits:positioning.stages},&variant,variant_limits)
        })?;
    Ok(RephFaceShapeResult{source,substitution_plan,positioning_plan,units_per_em,shaped})
}

/// Opt-in pres then abvs endpoint variants before metrics and GPOS.
/// Each stage has its own execution budget; structural and interior changes are rejected.
pub fn shape_font_face_mixed_matra_reph_variant(
    face:&FontFace<'_>,o:FaceShapeOptions<'_>,l:FaceShapeLimits,
    positioning:FaceStageRequest<'_>,indic:IndicJointRequest<'_>,probe:IndicProbeLimits,variant_limits:GsubProgramExecLimits,
)->Result<RephFaceShapeResult,Error>{
    if !matches!(&o.script,b"deva"|b"dev2")||o.substitution_tags.len()!=2||
        !o.substitution_tags.contains(b"rphf")||!o.substitution_tags.contains(b"half")||
        !o.alternates.is_empty(){return Err(Error::Unsupported("Mixed joint feature scope"));}
    let (source,substitution_plan,positioning_plan,units_per_em,shaped)=
        shape_font_face_execute(face,indic.text,o,l,None,|gs,gp,run,metrics,gd|{
            let sb=face.table(*b"GSUB").ok_or(Error::Unsupported("face shape missing GSUB"))?;
            let layout=parse_gsub_layout(sb,l.substitution_program.compile.layout)?;
            let pm=GposScalarFeatureMasks::build(gp.validated_plan().ok_or(Error::Invalid("Mixed joint GPOS plan"))?,
                run.scalars().len(),positioning.overrides,positioning.masks)?;
            let vp=build_gsub_base_plan(&layout,o.script,o.language,&[*b"pres"],l.substitution_plan)?
                .ok_or(Error::Unsupported("Matra variant language"))?;
            if vp.script!=o.script{return Err(Error::Unsupported("Matra variant script fallback"));}
            let variant=compile_gsub_plan_program(sb,&vp,gs.glyph_count(),gd,l.substitution_program)?;
            let ap=build_gsub_base_plan(&layout,o.script,o.language,&[*b"abvs"],l.substitution_plan)?
                .ok_or(Error::Unsupported("Reph variant language"))?;
            if ap.script!=o.script{return Err(Error::Unsupported("Reph variant script fallback"));}
            let abvs=compile_gsub_plan_program(sb,&ap,gs.glyph_count(),gd,l.substitution_program)?;
            execute_mixed_matra_variant_joint_inner(&layout,gs,gp,run,metrics,indic,o.flow,l.joint,probe,
                JointPositionStages{masks:&pm,specs:positioning.specs,limits:positioning.stages},&variant,variant_limits,Some(&abvs),None)
        })?;
    Ok(RephFaceShapeResult{source,substitution_plan,positioning_plan,units_per_em,shaped})
}

/// Opt-in traced mixed Indic variants and strict reordered component mapping.
/// Unsupported component classes and ambiguous ownership remain rejected.
/// Each stage has its own execution budget; structural and interior changes are rejected.
pub fn shape_font_face_mixed_matra_reph_variant_with_ligatures(
    face:&FontFace<'_>,o:FaceShapeOptions<'_>,l:FaceShapeLimits,
    positioning:FaceStageRequest<'_>,indic:IndicJointRequest<'_>,probe:IndicProbeLimits,variant_limits:GsubProgramExecLimits,ligatures:JointLigatureLimits,
)->Result<RephFaceShapeResult,Error>{
    if !matches!(&o.script,b"deva"|b"dev2")||o.substitution_tags.len()!=2||
        !o.substitution_tags.contains(b"rphf")||!o.substitution_tags.contains(b"half")||
        !o.alternates.is_empty(){return Err(Error::Unsupported("Mixed joint feature scope"));}
    let (source,substitution_plan,positioning_plan,units_per_em,shaped)=
        shape_font_face_execute(face,indic.text,o,l,Some(ligatures),|gs,gp,run,metrics,gd|{
            let sb=face.table(*b"GSUB").ok_or(Error::Unsupported("face shape missing GSUB"))?;
            let layout=parse_gsub_layout(sb,l.substitution_program.compile.layout)?;
            let pm=GposScalarFeatureMasks::build(gp.validated_plan().ok_or(Error::Invalid("Mixed joint GPOS plan"))?,
                run.scalars().len(),positioning.overrides,positioning.masks)?;
            let vp=build_gsub_base_plan(&layout,o.script,o.language,&[*b"pres"],l.substitution_plan)?
                .ok_or(Error::Unsupported("Matra variant language"))?;
            if vp.script!=o.script{return Err(Error::Unsupported("Matra variant script fallback"));}
            let variant=compile_gsub_plan_program(sb,&vp,gs.glyph_count(),gd,l.substitution_program)?;
            let ap=build_gsub_base_plan(&layout,o.script,o.language,&[*b"abvs"],l.substitution_plan)?
                .ok_or(Error::Unsupported("Reph variant language"))?;
            if ap.script!=o.script{return Err(Error::Unsupported("Reph variant script fallback"));}
            let abvs=compile_gsub_plan_program(sb,&ap,gs.glyph_count(),gd,l.substitution_program)?;
            execute_mixed_matra_variant_joint_inner(&layout,gs,gp,run,metrics,indic,o.flow,l.joint,probe,
                JointPositionStages{masks:&pm,specs:positioning.specs,limits:positioning.stages},&variant,variant_limits,Some(&abvs),Some((gd.ok_or(Error::Unsupported("Indic attachment missing GDEF"))?,ligatures)))
        })?;
    Ok(RephFaceShapeResult{source,substitution_plan,positioning_plan,units_per_em,shaped})
}
