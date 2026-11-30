//! Native T.88 generic-region header and causal arithmetic templates.
//! Context bits are assigned in reverse nominal reading order (LSB at
//! the nearest previously coded pixel); adaptive slots never move bits.
//! Scoped known-length arithmetic and MMR generic region reconstruction.
use crate::{Error,Result,MAX_BYTES};
use super::bitmap::{self,Bitmap,RegionInfo};

#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub struct Offset{pub x:i8,pub y:i8}
const fn at(x:i8,y:i8)->Offset{Offset{x,y}}
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum Template{T0,T1,T2,T3}
impl Template{
    pub fn from_code(code:u8)->Result<Self>{
        match code{0=>Ok(Self::T0),1=>Ok(Self::T1),2=>Ok(Self::T2),3=>Ok(Self::T3),
            _=>Err(Error::Invalid("JBIG2 generic template"))}
    }
    pub fn bits(self)->usize{match self{Self::T0=>16,Self::T1=>13,Self::T2|Self::T3=>10}}
    pub fn context_count(self)->usize{1usize<<self.bits()}
    pub fn adaptive_count(self)->usize{if self==Self::T0{4}else{1}}
    /// T.88 figures 8–11, read in nominal reading order. Independent
    /// of actual adaptive coordinates, including overlapping slots.
    pub fn sltp_context(self)->usize{match self{Self::T0=>0x9b25,Self::T1=>0x0795,Self::T2=>0x00e5,Self::T3=>0x0195}}
}
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct Neighborhood{template:Template,slots:[Offset;16]}
impl Neighborhood{
    pub fn new(template:Template,adaptive:&[Offset])->Result<Self>{
        if adaptive.len()!=template.adaptive_count(){return Err(Error::Invalid("JBIG2 adaptive pixel count"));}
        if adaptive.iter().any(|p|p.y>0||p.y==0&&p.x>=0){
            return Err(Error::Invalid("JBIG2 noncausal adaptive pixel"));
        }
        let a=adaptive[0];
        let mut slots=[at(0,0);16];
        // Figures 3–6: reverse reading order of nominal slots.
        match template{
            Template::T0=>slots.copy_from_slice(&[
                at(-1,0),at(-2,0),at(-3,0),at(-4,0),
                a,at(2,-1),at(1,-1),at(0,-1),at(-1,-1),at(-2,-1),adaptive[1],
                adaptive[2],at(1,-2),at(0,-2),at(-1,-2),adaptive[3]]),
            Template::T1=>slots[..13].copy_from_slice(&[
                at(-1,0),at(-2,0),at(-3,0),a,at(2,-1),at(1,-1),at(0,-1),at(-1,-1),at(-2,-1),
                at(2,-2),at(1,-2),at(0,-2),at(-1,-2)]),
            Template::T2=>slots[..10].copy_from_slice(&[
                at(-1,0),at(-2,0),a,at(1,-1),at(0,-1),at(-1,-1),at(-2,-1),
                at(1,-2),at(0,-2),at(-1,-2)]),
            Template::T3=>slots[..10].copy_from_slice(&[
                at(-1,0),at(-2,0),at(-3,0),at(-4,0),a,at(1,-1),at(0,-1),at(-1,-1),at(-2,-1),at(-3,-1)]),
        }
        Ok(Self{template,slots})
    }
    pub fn nominal(template:Template)->Self{
        let adaptive=[at(3,-1),at(-3,-1),at(2,-2),at(-2,-2)];
        match template{
            Template::T0=>Self::new(template,&adaptive),
            Template::T1=>Self::new(template,&adaptive[..1]),
            _=>Self::new(template,&[at(2,-1)]),
        }.expect("valid nominal JBIG2 template")
    }
    pub fn template(&self)->Template{self.template}
    pub fn slots(&self)->&[Offset]{&self.slots[..self.template.bits()]}
    /// The caller traverses in raster order; every slot is causal.
    pub fn context(&self,image:&Bitmap,x:u32,y:u32)->Result<usize>{
        if x>=image.width()||y>=image.height(){return Err(Error::Invalid("JBIG2 generic target coordinate"));}
        let mut cx=0usize;
        for (i,p) in self.slots().iter().enumerate(){
            if image.sample(i64::from(x)+i64::from(p.x),i64::from(y)+i64::from(p.y)){cx|=1usize<<i;}
        }
        Ok(cx)
    }
}
// Nominal rows are contiguous in reverse reading order. Shift each
// completed-row window left and insert its newly entering rightmost bit.
// The causal current-row history inserts the reconstructed pixel.
struct NominalRow{left:usize,prev:usize,older:usize,left_mask:usize,prev_mask:usize,older_mask:usize,prev_right:i64,older_right:i64,left_bits:u32,prev_bits:u32,prev_base:Option<usize>,older_base:Option<usize>,width:i64}
impl NominalRow{
    fn new(image:&Bitmap,y:u32,t:Template)->Self{
        let (left_bits,prev_bits,older_bits,prev_right,older_right) = match t{
            Template::T0=>(4,7,5,3,2),
            Template::T1=>(3,6,4,3,2),
            Template::T2=>(2,5,3,2,1),
            Template::T3=>(4,6,0,2,0),
        };
        let window=|bits:u32,right:i64,row:i64|{
            let mut v=0usize;
            for i in 0..bits{
                if image.sample(right-i64::from(i),row){v|=1<<i;}
            }
            v
        };
        let y=i64::from(y);
        Self{left:0,prev:window(prev_bits,prev_right,y-1),older:window(older_bits,older_right,y-2),
            left_mask:(1<<left_bits)-1,prev_mask:(1<<prev_bits)-1,older_mask:(1<<older_bits)-1,
            prev_right,older_right,left_bits,prev_bits,
            prev_base:if y>=1{Some((y-1) as usize*image.stride())}else{None},
            older_base:if y>=2{Some((y-2) as usize*image.stride())}else{None},width:i64::from(image.width())}
    }
    #[inline]
    fn context(&self)->usize{
        self.left|(self.prev<<self.left_bits)|(self.older<<(self.left_bits+self.prev_bits))
    }
    // All three windows occupy disjoint fields of one context word.
    // A single shift plus a field-boundary mask advances them together.
    fn combined_masks(&self)->(usize,u32,u32){
        let p=self.left_bits;
        let o=p+self.prev_bits;
        let mask=(self.left_mask&!1)|((self.prev_mask&!1)<<p)|((self.older_mask&!1)<<o);
        (mask,p,o)
    }
    // Fetch eight entering history bits in MSB-first order. Completed
    // rows have canonical zero padding; never read across a row boundary.
    #[inline]
    fn entering_byte(&self,image:&Bitmap,base:Option<usize>,col:i64)->u8{
        let Some(base)=base else{return 0;};
        if col<0||col>=self.width{return 0;}
        let col=col as usize;
        let index=col/8;
        let shift=col%8;
        let first=image.packed()[base+index];
        if shift==0{return first;}
        let second=if index+1<image.stride(){image.packed()[base+index+1]}else{0};
        (first<<shift)|(second>>(8-shift))
    }
    // Nominal entering offsets are constant and within 1..=4.
    // Read the aligned history byte pair directly; the bitmap's
    // canonical zero padding supplies pixels beyond the logical width.
    #[inline]
    fn entering_aligned_byte(&self,image:&Bitmap,base:Option<usize>,index:usize,shift:u32)->u8{
        let Some(base)=base else{return 0;};
        let stride=image.stride();
        let first=image.packed()[base+index];
        let second=if index+1<stride{image.packed()[base+index+1]}else{0};
        (first<<shift)|(second>>(8-shift))
    }
    // Sequential packed history reuses the next byte as the first byte
    // of the following group. Missing rows and right padding are zero.
    #[inline]
    fn history_byte(&self,image:&Bitmap,base:Option<usize>,index:usize)->u8{
        if index>=image.stride(){return 0;}
        match base{Some(base)=>image.packed()[base+index],None=>0}
    }
    #[inline]
    fn advance_entering(&mut self,bit:bool,prev:bool,older:bool){
        self.left=((self.left<<1)|usize::from(bit))&self.left_mask;
        self.prev=((self.prev<<1)|usize::from(prev))&self.prev_mask;
        self.older=((self.older<<1)|usize::from(older))&self.older_mask;
    }
    #[inline]
    fn advance(&mut self,image:&Bitmap,x:u32,_y:u32,bit:bool){
        let x=i64::from(x)+1;
        let sample=|base:Option<usize>,col:i64|->usize{
            if col<0||col>=self.width{return 0;}
            if let Some(base)=base{
                let col=col as usize;
                usize::from(image.packed()[base+col/8]&(0x80u8>>(col%8))!=0)
            }else{0}
        };
        self.left=((self.left<<1)|usize::from(bit))&self.left_mask;
        self.prev=((self.prev<<1)|sample(self.prev_base,x+self.prev_right))&self.prev_mask;
        if self.older_mask!=0{
            self.older=((self.older<<1)|sample(self.older_base,x+self.older_right))&self.older_mask;
        }
    }
}
#[cfg(test)]
#[test]
fn generic_combined_context_exhaustive(){
    let image=Bitmap::new(1,1,false).unwrap();
    for t in [Template::T0,Template::T1,Template::T2,Template::T3]{
        let mut row=NominalRow::new(&image,0,t);
        let (mask,p,o)=row.combined_masks();
        for cx in 0..t.context_count(){
            for incoming in 0usize..8{
                let older=incoming&4!=0&&row.older_mask!=0;
                let prev=incoming&2!=0;
                let bit=incoming&1!=0;
                row.left=cx&row.left_mask;
                row.prev=(cx>>p)&row.prev_mask;
                row.older=(cx>>o)&row.older_mask;
                row.advance_entering(bit,prev,older);
                let combined=((cx<<1)&mask)|usize::from(bit)|
                    (usize::from(prev)<<p)|(usize::from(older)<<o);
                assert_eq!(combined,row.context());
            }
        }
    }
}
#[cfg(test)]
#[test]
fn generic_entering_byte_matches_scalar_context(){
    for t in [Template::T0,Template::T1,Template::T2,Template::T3]{
        for w in 1u32..=65{
            let mut image=Bitmap::new(w,9,false).unwrap();
            for y in 0..9{
                if y==3||y==4{image.copy_previous_row(y).unwrap();continue;}
                let mut scalar=NominalRow::new(&image,y,t);
                let mut packed=NominalRow::new(&image,y,t);
                for start in (0..w).step_by(8){
                    let mut p=packed.entering_byte(&image,packed.prev_base,i64::from(start)+1+packed.prev_right);
                    let mut o=if packed.older_mask!=0{packed.entering_byte(&image,packed.older_base,i64::from(start)+1+packed.older_right)}else{0};
                    for x in start..(start+8).min(w){
                        assert_eq!(packed.context(),scalar.context(),"template {t:?}, width {w}, {x},{y}");
                        let bit=(x*13+y*7)%11<5;
                        image.set(x,y,bit).unwrap();
                        scalar.advance(&image,x,y,bit);
                        packed.advance_entering(bit,p&0x80!=0,o&0x80!=0);
                        p <<= 1;o <<= 1;
                    }
                    assert_eq!(packed.context(),scalar.context());
                }
            }
        }
    }
}
#[cfg(test)]
#[test]
fn generic_rolling_nominal_matches_general(){
    for t in [Template::T0,Template::T1,Template::T2,Template::T3]{
        let n=Neighborhood::nominal(t);
        for w in [1u32,2,7,8,9,15,16,17,33,65]{
            let mut image=Bitmap::new(w,9,false).unwrap();
            for y in 0..9{
                // Simulate copied rows as well as explicit reconstruction.
                if y==3||y==4{image.copy_previous_row(y).unwrap();continue;}
                let mut row=NominalRow::new(&image,y,t);
                for x in 0..w{
                    assert_eq!(row.context(),n.context(&image,x,y).unwrap(),"template {t:?}, {x},{y}");
                    let bit=(x*13+y*7)%11<5;
                    image.set(x,y,bit).unwrap();
                    row.advance(&image,x,y,bit);
                }
            }
        }
    }
}
#[derive(Debug,Clone,PartialEq,Eq)]
pub enum Coding{Mmr,Arithmetic{neighborhood:Neighborhood,typical_prediction:bool}}
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct GenericHeader{pub region:RegionInfo,pub coding:Coding}
/// T.88 7.4.6 header syntax; entropy payload is opaque and returned
/// unchanged. Known-length segment bodies only. MMR+TPGD is outside this
/// scoped implementation. Extended/color template amendments unsupported.
pub fn parse(data:&[u8])->Result<(GenericHeader,&[u8])>{
    if data.len()>MAX_BYTES{return Err(Error::Limit("JBIG2 generic segment bytes"));}
    let (region,rest)=bitmap::parse_region(data)?;
    let (&flags,rest)=rest.split_first().ok_or(Error::Invalid("JBIG2 generic flags"))?;
    if flags&0xf0!=0{return Err(Error::Unsupported("JBIG2 generic reserved flags"));}
    let template=Template::from_code((flags>>1)&3)?;
    let typical=flags&8!=0;
    if flags&1!=0{
        if template!=Template::T0||typical{return Err(Error::Unsupported("JBIG2 MMR flags"));}
        return Ok((GenericHeader{region,coding:Coding::Mmr},rest));
    }
    let count=template.adaptive_count();
    let bytes=rest.get(..count*2).ok_or(Error::Invalid("JBIG2 adaptive pixels truncated"))?;
    let mut adaptive=[at(0,0);4];
    for (i,p) in bytes.chunks_exact(2).enumerate(){adaptive[i]=at(p[0] as i8,p[1] as i8);}
    let neighborhood=Neighborhood::new(template,&adaptive[..count])?;
    Ok((GenericHeader{region,coding:Coding::Arithmetic{neighborhood,typical_prediction:typical}},&rest[count*2..]))
}

/// T.88 7.2.7 and 7.4.6: bounded immediate generic arithmetic segment
/// extent. The header height is an upper bound; the trailer gives the actual
/// encoded rows. Scan only after the adaptive header, respecting byte
/// stuffing. Return payload including FF AC but excluding the row count.
/// This subset requires a finite, nonzero declared height and actual rows.
pub(crate) fn parse_indeterminate(data:&[u8])->Result<(GenericHeader,&[u8],usize)>{
    let (mut h,payload)=parse(data)?;
    if matches!(h.coding,Coding::Mmr){
        return Err(Error::Unsupported("JBIG2 indeterminate MMR length"));
    }
    let marker=payload.windows(2).position(|p|p[0]==255&&p[1]>0x8f)
        .ok_or(Error::Invalid("JBIG2 indeterminate missing marker"))?;
    if payload[marker+1]!=0xac{
        return Err(Error::Invalid("JBIG2 indeterminate unexpected marker"));
    }
    let end=marker+2;
    let count=payload.get(end..end+4).ok_or(Error::Invalid("JBIG2 indeterminate row count"))?;
    let rows=u32::from_be_bytes([count[0],count[1],count[2],count[3]]);
    if rows==0||rows>h.region.height{
        return Err(Error::Invalid("JBIG2 indeterminate actual rows"));
    }
    h.region.height=rows;
    let used=data.len()-payload.len()+end+4;
    Ok((h,&payload[..end],used))
}
pub(crate) fn parse_segment(data:&[u8],indeterminate:bool)->Result<(GenericHeader,&[u8])>{
    if !indeterminate{return parse(data);}
    let (h,p,used)=parse_indeterminate(data)?;
    if used!=data.len(){return Err(Error::Invalid("JBIG2 indeterminate segment span"));}
    Ok((h,p))
}

/// Maximum conservative per-region work units (neighbor reads, pixel writes
/// and optional row prediction decisions). This is not a wall-time estimate.
pub const MAX_GENERIC_WORK:u64=100_000_000;
#[derive(Debug,PartialEq,Eq)]
pub struct DecodedGeneric{
    pub region:RegionInfo,
    pub bitmap:Bitmap,
    pub decisions:usize,
    pub copied_rows:u32,
}

/// Decode a complete arithmetic-coded generic region segment body, using
/// fresh contexts. The upper-bound work and decision budgets are checked
/// before allocation or pixel reconstruction. TPGD toggles LTP using the
/// SLTP context in the same bank; a typical first row is all zero.
/// No external skip bitmap, MMR, retained contexts or unknown-length
/// segment is supported. Explicit arithmetic termination is required.
pub fn decode_arithmetic(data:&[u8],work_limit:u64)->Result<DecodedGeneric>{
    let (header,payload)=parse(data)?;
    decode_arithmetic_body(header,payload,work_limit)
}
fn decode_arithmetic_body(header:GenericHeader,payload:&[u8],work_limit:u64)->Result<DecodedGeneric>{
    decode_arithmetic_impl(header,payload,work_limit,true)
}
fn decode_arithmetic_impl(header:GenericHeader,payload:&[u8],work_limit:u64,use_rolling:bool)->Result<DecodedGeneric>{
    // Aligned packed history avoids repeated coordinate arithmetic; the
    // canonical row padding and bounded byte index preserve edge semantics.
    decode_arithmetic_reconstruction::<true,true,true,true,true,false>(header,payload,work_limit,use_rolling)
}
fn decode_arithmetic_reconstruction<const PACKED:bool,const PREFETCH:bool,const COMBINED:bool,const ROW_REGISTER:bool,const BYTE_HISTORY:bool,const STREAM_HISTORY:bool>(header:GenericHeader,payload:&[u8],work_limit:u64,use_rolling:bool)->Result<DecodedGeneric>{
    use super::qm::{Context,Decoder};
    let (neighborhood,typical_prediction)=match header.coding{
        Coding::Arithmetic{neighborhood,typical_prediction}=>(neighborhood,typical_prediction),
        Coding::Mmr=>return Err(Error::Unsupported("JBIG2 generic MMR decoder")),
    };
    let r=header.region;
    let template=neighborhood.template();
    let area=u64::from(r.width)*u64::from(r.height);
    let row_work=if typical_prediction{u64::from(r.height)}else{0};
    let work=area.checked_mul(template.bits()as u64+1).and_then(|n|n.checked_add(row_work))
        .ok_or(Error::Limit("JBIG2 generic work"))?;
    if work>work_limit.min(MAX_GENERIC_WORK){return Err(Error::Limit("JBIG2 generic work"));}
    let upper=usize::try_from(area.checked_add(row_work).ok_or(Error::Limit("JBIG2 generic decisions"))?)
        .map_err(|_|Error::Limit("JBIG2 generic decisions"))?;
    let mut decoder=Decoder::new(payload,upper)?;
    let mut contexts=Vec::new();
    contexts.try_reserve_exact(template.context_count()).map_err(|_|Error::Limit("JBIG2 generic contexts"))?;
    contexts.resize(template.context_count(),Context::default());
    let mut image=Bitmap::new(r.width,r.height,false)?;
    let mut ltp=false;
    let mut decisions=0usize;
    let mut copied_rows=0u32;
    let nominal=use_rolling&&neighborhood==Neighborhood::nominal(template);
    for y in 0..r.height{
        if typical_prediction{
            let sltp=decoder.decode(&mut contexts[template.sltp_context()])?!=0;
            decisions+=1;
            ltp^=sltp;
            if ltp{
                copied_rows+=1;
                if y!=0{image.copy_previous_row(y)?;}
                continue;
            }
        }
        if nominal{
            let mut row=NominalRow::new(&image,y,template);
            if PACKED&&PREFETCH&&COMBINED&&ROW_REGISTER{
                // Retain the complete causal context across byte
                // boundaries; completed-row history is immutable.
                let (mask,p,o)=row.combined_masks();
                let mut cx=row.context();
                let mut prev_first=if STREAM_HISTORY{row.history_byte(&image,row.prev_base,0)}else{0};
                let mut older_first=if STREAM_HISTORY&&row.older_mask!=0{row.history_byte(&image,row.older_base,0)}else{0};
                for start in (0..r.width).step_by(8){
                    let end=start.saturating_add(8).min(r.width);
                    let mut byte=0u8;
                    let mut prev=if STREAM_HISTORY{
                        let next=row.history_byte(&image,row.prev_base,(start/8) as usize+1);
                        let shift=(1+row.prev_right) as u32;
                        let value=(prev_first<<shift)|(next>>(8-shift));
                        prev_first=next;
                        value
                    }else if BYTE_HISTORY{
                        row.entering_aligned_byte(&image,row.prev_base,(start/8) as usize,(1+row.prev_right) as u32)
                    }else{row.entering_byte(&image,row.prev_base,i64::from(start)+1+row.prev_right)};
                    let mut older=if row.older_mask==0{0}else if STREAM_HISTORY{
                        let next=row.history_byte(&image,row.older_base,(start/8) as usize+1);
                        let shift=(1+row.older_right) as u32;
                        let value=(older_first<<shift)|(next>>(8-shift));
                        older_first=next;
                        value
                    }else if BYTE_HISTORY{
                        row.entering_aligned_byte(&image,row.older_base,(start/8) as usize,(1+row.older_right) as u32)
                    }else{row.entering_byte(&image,row.older_base,i64::from(start)+1+row.older_right)};
                    for _ in start..end{
                        let bit=decoder.decode(&mut contexts[cx])?!=0;
                        decisions+=1;
                        byte=(byte<<1)|u8::from(bit);
                        cx=((cx<<1)&mask)|usize::from(bit)|
                            (usize::from(prev>>7)<<p)|(usize::from(older>>7)<<o);
                        prev <<= 1;
                        older <<= 1;
                    }
                    byte <<= 8-(end-start);
                    image.write_row_byte(y,start/8,byte)?;
                }
            }else if PACKED{
                // Reconstruct one byte at a time, keeping the causal context
                // update per decision; only the final byte may be partial.
                for start in (0..r.width).step_by(8){
                    let end=start.saturating_add(8).min(r.width);
                    let mut byte=0u8;
                    let mut prev=if PREFETCH{row.entering_byte(&image,row.prev_base,i64::from(start)+1+row.prev_right)}else{0};
                    let mut older=if PREFETCH&&row.older_mask!=0{row.entering_byte(&image,row.older_base,i64::from(start)+1+row.older_right)}else{0};
                    if PREFETCH&&COMBINED{
                        let (mask,p,o)=row.combined_masks();
                        let mut cx=row.context();
                        for _ in start..end{
                            let bit=decoder.decode(&mut contexts[cx])?!=0;
                            decisions+=1;
                            byte=(byte<<1)|u8::from(bit);
                            cx=((cx<<1)&mask)|usize::from(bit)|
                                ((usize::from(prev>>7))<<p)|
                                ((usize::from(older>>7))<<o);
                            prev <<= 1;
                            older <<= 1;
                        }
                        row.left=cx&row.left_mask;
                        row.prev=(cx>>p)&row.prev_mask;
                        row.older=(cx>>o)&row.older_mask;
                    }else if PREFETCH{
                        for _ in start..end{
                            let bit=decoder.decode(&mut contexts[row.context()])?!=0;
                            decisions+=1;
                            byte=(byte<<1)|u8::from(bit);
                            row.advance_entering(bit,prev&0x80!=0,older&0x80!=0);
                            prev <<= 1;
                            older <<= 1;
                        }
                    }else{
                        for x in start..end{
                            let bit=decoder.decode(&mut contexts[row.context()])?!=0;
                            decisions+=1;
                            byte=(byte<<1)|u8::from(bit);
                            row.advance(&image,x,y,bit);
                        }
                    }
                    byte <<= 8-(end-start);
                    image.write_row_byte(y,start/8,byte)?;
                }
            }else{
                for x in 0..r.width{
                    let bit=decoder.decode(&mut contexts[row.context()])?!=0;
                    decisions+=1;
                    image.set(x,y,bit)?;
                    row.advance(&image,x,y,bit);
                }
            }
        }else{
            for x in 0..r.width{
                let cx=neighborhood.context(&image,x,y)?;
                let bit=decoder.decode(&mut contexts[cx])?!=0;
                decisions+=1;
                image.set(x,y,bit)?;
            }
        }
    }
    // Marker fill is normative, not an authenticity check; unused encoded
    // bytes before the marker may occur and are not a decision-count proof.
    Ok(DecodedGeneric{region:r,bitmap:image,decisions,copied_rows})
}


#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum DecodeStats{
    Arithmetic{decisions:usize,copied_rows:u32},
    Mmr{mode_counts:[u64;9],encoded_bits:usize,eofb_present:bool},
}
#[derive(Debug,PartialEq,Eq)]
pub struct DecodedRegion{
    pub region:RegionInfo,
    pub bitmap:Bitmap,
    pub stats:DecodeStats,
}
/// Dispatch a single known-length generic segment body through its native
/// coding algorithm. The header is parsed once, both paths preserve the
/// common region metadata and return canonical MSB-first black=1 bitmaps.
/// MMR uses T.88's optional EOFB rule, not the stricter standalone T.6 API.
/// The unified work cap includes the MMR packed-byte conversion; arithmetic
/// retains its existing conservative per-pixel bound. This is not a page
/// decoder and does not apply page-level combination-operator overrides.
pub fn decode_region(data:&[u8],work_limit:u64)->Result<DecodedRegion>{
    let (header,payload)=parse(data)?;
    decode_region_body(header,payload,work_limit)
}
pub(crate) fn decode_region_body(header:GenericHeader,payload:&[u8],work_limit:u64)->Result<DecodedRegion>{
    let limit=work_limit.min(MAX_GENERIC_WORK);
    if matches!(&header.coding,Coding::Mmr){
        let r=header.region;
        let packed_len=u64::from(r.width).div_ceil(8)*u64::from(r.height);
        // from_packed initializes, copies and canonicalizes the packed rows.
        let copy_work=packed_len*3;
        let remaining=limit.checked_sub(copy_work).ok_or(Error::Limit("JBIG2 generic MMR conversion"))?;
        let decoded=crate::filters::ccitt::decode_mmr_known_length(payload,r.width,r.height,remaining)?;
        let image=Bitmap::from_packed(r.width,r.height,&decoded.packed)?;
        Ok(DecodedRegion{region:r,bitmap:image,stats:DecodeStats::Mmr{
            mode_counts:decoded.mode_counts,encoded_bits:decoded.encoded_bits,eofb_present:decoded.eofb_present,
        }})
    }else{
        let decoded=decode_arithmetic_body(header,payload,limit)?;
        Ok(DecodedRegion{region:decoded.region,bitmap:decoded.bitmap,stats:DecodeStats::Arithmetic{
            decisions:decoded.decisions,copied_rows:decoded.copied_rows,
        }})
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    const T:[Template;4]=[Template::T0,Template::T1,Template::T2,Template::T3];
    fn body(flags:u8,at_bytes:&[u8])->Vec<u8>{
        let mut b=Vec::new();for v in [13u32,7,2,3]{b.extend(v.to_be_bytes());}
        b.push(0);b.push(flags);b.extend(at_bytes);b
    }
    #[test]
    fn generic_full_decode_paired_performance(){
        if std::env::var_os("RPCORE_GENERIC_BENCH").is_none(){return;}
        use std::{hint::black_box,time::Instant};
        let mut rng=0x761be923u32;
        let mut payload=Vec::with_capacity(131074);
        for _ in 0..131072{
            rng=rng.wrapping_mul(1664525).wrapping_add(1013904223);
            payload.push((rng>>24) as u8 & 0x7f);
        }
        payload.extend_from_slice(&[255,172]);
        for template in T{
            for typical_prediction in [false,true]{
                let header=GenericHeader{
                    region:RegionInfo{width:1024,height:768,x:0,y:0,op:bitmap::ComposeOp::Or},
                    coding:Coding::Arithmetic{neighborhood:Neighborhood::nominal(template),typical_prediction},
                };
                let run=|packed:bool|{
                    let start=Instant::now();
                    let d=if packed{decode_arithmetic_reconstruction::<true,true,true,false,false,false>(header.clone(),black_box(&payload),MAX_GENERIC_WORK,true)}else{decode_arithmetic_reconstruction::<true,true,false,false,false,false>(header.clone(),black_box(&payload),MAX_GENERIC_WORK,true)}.unwrap();
                    (start.elapsed().as_nanos(),black_box(d))
                };
                let mut rolling=Vec::new();let mut general=Vec::new();
                for i in 0..7{
                    let (a,b)=if i%2==0{(run(true),run(false))}else{let b=run(false);(run(true),b)};
                    assert_eq!(a.1,b.1);
                    if i==0{
                        println!("Generic workload {:?} tp {} decisions {} copied_rows {}",template,typical_prediction,a.1.decisions,a.1.copied_rows);
                    }else{rolling.push(a.0);general.push(b.0);}
                }
                rolling.sort_unstable();general.sort_unstable();
                let a=(rolling[2]+rolling[3])/2;let b=(general[2]+general[3])/2;
                assert!(a>0&&b>0);
                println!("Generic combined context {:?} tp {}: combined_ns {a} separate_ns {b} speedup {:.4} trials 6 pixels 786432",template,typical_prediction,b as f64/a as f64);
            }
        }
    }
    #[test]
    fn generic_row_register_paired_performance(){
        if std::env::var_os("RPCORE_GENERIC_BENCH").is_none(){return;}
        use std::{hint::black_box,time::Instant};
        let mut rng=0x761be923u32;
        let mut payload=Vec::with_capacity(131074);
        for _ in 0..131072{
            rng=rng.wrapping_mul(1664525).wrapping_add(1013904223);
            payload.push((rng>>24) as u8 & 0x7f);
        }
        payload.extend_from_slice(&[255,172]);
        for template in T{
            for typical_prediction in [false,true]{
                let header=GenericHeader{
                    region:RegionInfo{width:1024,height:768,x:0,y:0,op:bitmap::ComposeOp::Or},
                    coding:Coding::Arithmetic{neighborhood:Neighborhood::nominal(template),typical_prediction},
                };
                let run=|packed:bool|{
                    let start=Instant::now();
                    let d=if packed{decode_arithmetic_reconstruction::<true,true,true,true,false,false>(header.clone(),black_box(&payload),MAX_GENERIC_WORK,true)}else{decode_arithmetic_reconstruction::<true,true,true,false,false,false>(header.clone(),black_box(&payload),MAX_GENERIC_WORK,true)}.unwrap();
                    (start.elapsed().as_nanos(),black_box(d))
                };
                let mut rolling=Vec::new();let mut general=Vec::new();
                for i in 0..7{
                    let (a,b)=if i%2==0{(run(true),run(false))}else{let b=run(false);(run(true),b)};
                    assert_eq!(a.1,b.1);
                    if i==0{
                        println!("Generic workload {:?} tp {} decisions {} copied_rows {}",template,typical_prediction,a.1.decisions,a.1.copied_rows);
                    }else{rolling.push(a.0);general.push(b.0);}
                }
                rolling.sort_unstable();general.sort_unstable();
                let a=(rolling[2]+rolling[3])/2;let b=(general[2]+general[3])/2;
                assert!(a>0&&b>0);
                println!("Generic row register {:?} tp {}: row_ns {a} byte_ns {b} speedup {:.4} trials 6 pixels 786432",template,typical_prediction,b as f64/a as f64);
            }
        }
    }
    #[test]
    fn generic_aligned_history_paired_performance(){
        if std::env::var_os("RPCORE_GENERIC_BENCH").is_none(){return;}
        generic_stream_history_paired_performance();
        use std::{hint::black_box,time::Instant};
        let mut rng=0x761be923u32;
        let mut payload=Vec::with_capacity(131074);
        for _ in 0..131072{
            rng=rng.wrapping_mul(1664525).wrapping_add(1013904223);
            payload.push((rng>>24) as u8 & 0x7f);
        }
        payload.extend_from_slice(&[255,172]);
        for template in T{
            for typical_prediction in [false,true]{
                let header=GenericHeader{
                    region:RegionInfo{width:1024,height:768,x:0,y:0,op:bitmap::ComposeOp::Or},
                    coding:Coding::Arithmetic{neighborhood:Neighborhood::nominal(template),typical_prediction},
                };
                let run=|packed:bool|{
                    let start=Instant::now();
                    let d=if packed{decode_arithmetic_reconstruction::<true,true,true,true,true,false>(header.clone(),black_box(&payload),MAX_GENERIC_WORK,true)}else{decode_arithmetic_reconstruction::<true,true,true,true,false,false>(header.clone(),black_box(&payload),MAX_GENERIC_WORK,true)}.unwrap();
                    (start.elapsed().as_nanos(),black_box(d))
                };
                let mut rolling=Vec::new();let mut general=Vec::new();
                for i in 0..7{
                    let (a,b)=if i%2==0{(run(true),run(false))}else{let b=run(false);(run(true),b)};
                    assert_eq!(a.1,b.1);
                    if i==0{
                        println!("Generic workload {:?} tp {} decisions {} copied_rows {}",template,typical_prediction,a.1.decisions,a.1.copied_rows);
                    }else{rolling.push(a.0);general.push(b.0);}
                }
                rolling.sort_unstable();general.sort_unstable();
                let a=(rolling[2]+rolling[3])/2;let b=(general[2]+general[3])/2;
                assert!(a>0&&b>0);
                println!("Generic aligned history {:?} tp {}: aligned_ns {a} baseline_ns {b} speedup {:.4} trials 6 pixels 786432",template,typical_prediction,b as f64/a as f64);
            }
        }
    }
    fn generic_stream_history_paired_performance(){
        if std::env::var_os("RPCORE_GENERIC_BENCH").is_none(){return;}
        use std::{hint::black_box,time::Instant};
        let mut rng=0x761be923u32;
        let mut payload=Vec::with_capacity(131074);
        for _ in 0..131072{
            rng=rng.wrapping_mul(1664525).wrapping_add(1013904223);
            payload.push((rng>>24) as u8 & 0x7f);
        }
        payload.extend_from_slice(&[255,172]);
        for template in T{
            for typical_prediction in [false,true]{
                let header=GenericHeader{
                    region:RegionInfo{width:1024,height:768,x:0,y:0,op:bitmap::ComposeOp::Or},
                    coding:Coding::Arithmetic{neighborhood:Neighborhood::nominal(template),typical_prediction},
                };
                let run=|packed:bool|{
                    let start=Instant::now();
                    let d=if packed{decode_arithmetic_reconstruction::<true,true,true,true,true,true>(header.clone(),black_box(&payload),MAX_GENERIC_WORK,true)}else{decode_arithmetic_reconstruction::<true,true,true,true,true,false>(header.clone(),black_box(&payload),MAX_GENERIC_WORK,true)}.unwrap();
                    (start.elapsed().as_nanos(),black_box(d))
                };
                let mut rolling=Vec::new();let mut general=Vec::new();
                for i in 0..7{
                    let (a,b)=if i%2==0{(run(true),run(false))}else{let b=run(false);(run(true),b)};
                    assert_eq!(a.1,b.1);
                    if i==0{
                        println!("Generic workload {:?} tp {} decisions {} copied_rows {}",template,typical_prediction,a.1.decisions,a.1.copied_rows);
                    }else{rolling.push(a.0);general.push(b.0);}
                }
                rolling.sort_unstable();general.sort_unstable();
                let a=(rolling[2]+rolling[3])/2;let b=(general[2]+general[3])/2;
                assert!(a>0&&b>0);
                println!("Generic streamed history {:?} tp {}: streamed_ns {a} baseline_ns {b} speedup {:.4} trials 6 pixels 786432",template,typical_prediction,b as f64/a as f64);
            }
        }
    }
    #[test]
    fn generic_production_matches_general_decode(){
        let payload=[0x12,0x34,0x56,0x78,255,172];
        for template in T{
            for typical_prediction in [false,true]{
                for width in [1,2,3,4,5,6,7,8,9,15,16,17,31,32,33,65,129]{
                    let header=GenericHeader{
                        region:RegionInfo{width,height:9,x:0,y:0,op:bitmap::ComposeOp::Or},
                        coding:Coding::Arithmetic{neighborhood:Neighborhood::nominal(template),typical_prediction},
                    };
                    let a=decode_arithmetic_body(header.clone(),&payload,MAX_GENERIC_WORK).unwrap();
                    let scalar=decode_arithmetic_reconstruction::<false,false,false,false,false,false>(header.clone(),&payload,MAX_GENERIC_WORK,true).unwrap();
                    let b=decode_arithmetic_impl(header.clone(),&payload,MAX_GENERIC_WORK,false).unwrap();
                    let packed_history_scalar=decode_arithmetic_reconstruction::<true,false,false,false,false,false>(header.clone(),&payload,MAX_GENERIC_WORK,true).unwrap();
                    let separate=decode_arithmetic_reconstruction::<true,true,false,false,false,false>(header.clone(),&payload,MAX_GENERIC_WORK,true).unwrap();
                    let byte_register=decode_arithmetic_reconstruction::<true,true,true,false,false,false>(header.clone(),&payload,MAX_GENERIC_WORK,true).unwrap();
                    let aligned_history=decode_arithmetic_reconstruction::<true,true,true,true,true,false>(header.clone(),&payload,MAX_GENERIC_WORK,true).unwrap();
                    let previous_history=decode_arithmetic_reconstruction::<true,true,true,true,false,false>(header.clone(),&payload,MAX_GENERIC_WORK,true).unwrap();
                    let streamed=decode_arithmetic_reconstruction::<true,true,true,true,true,true>(header.clone(),&payload,MAX_GENERIC_WORK,true).unwrap();
                    assert_eq!(a,streamed);
                    assert_eq!(a,previous_history);
                    assert_eq!(a,aligned_history);
                    assert_eq!(a,byte_register);
                    assert_eq!(a,separate);
                    assert_eq!(a,packed_history_scalar);
                    assert_eq!(a,scalar);
                    assert_eq!(a,b);
                }
            }
        }
    }
    #[test]fn generic_nominal_one_hot(){
        // Independent coordinate lists in high-to-low reading order
        // from T.88 figures 3–6.
        let expected:[&[(i8,i8)];4]=[
            &[(-2,-2),(-1,-2),(0,-2),(1,-2),(2,-2),(-3,-1),(-2,-1),(-1,-1),(0,-1),(1,-1),(2,-1),(3,-1),(-4,0),(-3,0),(-2,0),(-1,0)],
            &[(-1,-2),(0,-2),(1,-2),(2,-2),(-2,-1),(-1,-1),(0,-1),(1,-1),(2,-1),(3,-1),(-3,0),(-2,0),(-1,0)],
            &[(-1,-2),(0,-2),(1,-2),(-2,-1),(-1,-1),(0,-1),(1,-1),(2,-1),(-2,0),(-1,0)],
            &[(-3,-1),(-2,-1),(-1,-1),(0,-1),(1,-1),(2,-1),(-4,0),(-3,0),(-2,0),(-1,0)],
        ];
        for (t,positions) in T.into_iter().zip(expected){
            let n=Neighborhood::nominal(t);
            assert_eq!(t.context_count(),1<<positions.len());
            for (i,&(x,y)) in positions.iter().enumerate(){
                let mut b=Bitmap::new(16,6,false).unwrap();
                b.set((8+i32::from(x))as u32,(3+i32::from(y))as u32,true).unwrap();
                assert_eq!(n.context(&b,8,3).unwrap(),1<<(positions.len()-1-i));
            }
        }
    }
    #[test]fn generic_sltp_figure_vectors(){
        // Literal reading-order pixel patterns from Figures 8–11.
        let patterns=["1001101100100101","0011110010101","0011100101","0110010101"];
        for (t,p) in T.into_iter().zip(patterns){
            let n=Neighborhood::nominal(t);let mut b=Bitmap::new(16,6,false).unwrap();
            for (slot,v) in n.slots().iter().rev().zip(p.bytes()){
                b.set((8+i32::from(slot.x))as u32,(3+i32::from(slot.y))as u32,v==b'1').unwrap();
            }
            assert_eq!(n.context(&b,8,3).unwrap(),t.sltp_context());
            assert_eq!(usize::from_str_radix(p,2).unwrap(),t.sltp_context());
        }
    }
    #[test]fn generic_adaptive_slots_and_duplicates(){
        let n=Neighborhood::new(Template::T0,&[at(-1,0),at(-1,0),at(127,-1),at(-128,-128)]).unwrap();
        let mut b=Bitmap::new(140,4,false).unwrap();
        b.set(0,2,true).unwrap();b.set(128,1,true).unwrap();
        assert_eq!(n.context(&b,1,2).unwrap(),(1<<0)|(1<<4)|(1<<10)|(1<<11));
        assert_eq!(n.template().sltp_context(),0x9b25);
        for t in T{
            let n=Neighborhood::new(t,&vec![at(-1,0);t.adaptive_count()]).unwrap();
            let mut b=Bitmap::new(3,1,false).unwrap();b.set(0,0,true).unwrap();
            let want=match t{Template::T0=>0x8c11,Template::T1=>9,Template::T2=>5,Template::T3=>17};
            assert_eq!(n.context(&b,1,0).unwrap(),want);
        }
    }
    #[test]fn generic_causality_and_edges(){
        for t in T{
            for bad in [at(0,0),at(1,0),at(-1,1),at(0,127)]{
                assert!(Neighborhood::new(t,&vec![bad;t.adaptive_count()]).is_err());
            }
            assert!(Neighborhood::new(t,&[]).is_err());
            let b=Bitmap::new(3,3,true).unwrap();let n=Neighborhood::nominal(t);
            assert_eq!(n.context(&b,0,0).unwrap(),0);
            assert_eq!(n.context(&b,2,0).unwrap(),3);
            assert!(n.context(&b,3,0).is_err());assert!(n.context(&b,0,3).is_err());
        }
        assert!(Template::from_code(4).is_err());
    }
    #[test]fn generic_header_payload_offsets(){
        for (code,t) in T.into_iter().enumerate(){
            let a=if code==0{vec![3,255,253,255,2,254,254,254]}else{vec![if code==1{3}else{2},255]};
            let mut b=body((code as u8)*2|8,&a);
            for end in 0..b.len(){assert!(parse(&b[..end]).is_err());}
            b.extend([0x84,0xff,0xac]);
            let (h,p)=parse(&b).unwrap();
            assert_eq!((h.region.width,h.region.height,h.region.x,h.region.y),(13,7,2,3));
            assert_eq!(h.coding,Coding::Arithmetic{neighborhood:Neighborhood::nominal(t),typical_prediction:true});
            assert_eq!(p,[0x84,0xff,0xac]);
        }
        let b=body(1,&[0xaa,0xbb]);let (h,p)=parse(&b).unwrap();
        assert_eq!(h.coding,Coding::Mmr);assert_eq!(p,[0xaa,0xbb]);
    }
    #[test]fn generic_header_invalid_and_signed(){
        for f in [3,5,7,9,0x10,0x80,0xff]{assert!(parse(&body(f,&[255;8])).is_err());}
        assert!(parse(&body(2,&[0,0])).is_err());
        assert!(parse(&body(2,&[127,1])).is_err());
        let b=body(6,&[128,128]);let (h,_)=parse(&b).unwrap();
        match h.coding{Coding::Arithmetic{neighborhood,..}=>assert_eq!(neighborhood.slots()[4],at(-128,-128)),_=>panic!("expected arithmetic")}
    }

    fn unhex(s:&str)->Vec<u8>{
        s.as_bytes().chunks_exact(2).map(|b|u8::from_str_radix(std::str::from_utf8(b).unwrap(),16).unwrap()).collect()
    }
    fn fixture(w:u32,h:u32,flags:u8,adaptive:&[u8],code:&str)->Vec<u8>{
        let mut data=Vec::new();
        for n in [w,h,2,3]{data.extend(n.to_be_bytes());}
        data.push(2); // XOR, common region metadata only.
        data.push(flags);data.extend(adaptive);data.extend(unhex(code));data
    }
    // Separate offline JavaScript arithmetic encoder, Annex E interval
    // selection and byteout/flush. Shared normative probability table.
    // Pixel references come from unpacked source rows, high-to-low
    // nominal coordinate lists, independently of the Rust bitmap code.
    fn check(w:u32,flags:u8,adaptive:&[u8],code:&str,packed:&str,decisions:usize,copied:u32){
        let data=fixture(w,8,flags,adaptive,code);
        let d=decode_arithmetic(&data,MAX_GENERIC_WORK).unwrap();
        assert_eq!((d.region.width,d.region.height,d.region.x,d.region.y),(w,8,2,3));
        assert_eq!(d.region.op,bitmap::ComposeOp::Xor);
        assert_eq!((d.bitmap.width(),d.bitmap.height()),(w,8));
        assert_eq!(d.bitmap.packed(),unhex(packed).as_slice());
        assert_eq!((d.decisions,d.copied_rows),(decisions,copied));
        let again=decode_arithmetic(&data,MAX_GENERIC_WORK).unwrap();
        assert_eq!(d,again);
    }
    #[test]fn generic_decode_template0_reference(){
        check(13,0,&[3,255,253,255,2,254,254,254],"c8bddaa7e0696a8f21c215feff7fffac",
            "9130e0e00000e0e091304a50aaa85b48",104,0);
    }
    #[test]fn generic_decode_template1_prediction_reference(){
        check(14,10,&[3,255],"b7536866348bffac",
            "00000000fffcfffcfffcb4a455545554",50,5);
    }
    #[test]fn generic_decode_template2_reference(){
        check(15,4,&[2,255],"483230ed786d39a11ce4ca597ca6b3ffac",
            "1332e1e00000f0e099124a5aaaaada48",120,0);
    }
    #[test]fn generic_decode_template3_prediction_reference(){
        check(16,14,&[2,255],"b70c7c882eb7ffac",
            "00000000ffffffffffff94a555555555",56,5);
    }
    #[test]fn generic_decode_adaptive_and_narrow_reference(){
        check(17,8,&[255,0,4,255,0,253,251,254],"b42e1345ba7fffac",
            "0000000000000000000000000000004b4a00aaaa80aaaa80",42,6);
        check(1,14,&[1,254],"ba2fffac","0000808080800000",10,6);
    }
    #[test]fn generic_decode_work_limits(){
        let data=fixture(13,8,0,&[3,255,253,255,2,254,254,254],"c8bddaa7e0696a8f21c215feff7fffac");
        assert!(matches!(decode_arithmetic(&data,13*8*17-1),Err(Error::Limit(_))));
        assert!(decode_arithmetic(&data,13*8*17).is_ok());
        let data=fixture(14,8,10,&[3,255],"b7536866348bffac");
        assert!(matches!(decode_arithmetic(&data,14*8*14+7),Err(Error::Limit(_))));
        assert!(decode_arithmetic(&data,14*8*14+8).is_ok());
        let huge=fixture(10_000,10_000,0,&[3,255,253,255,2,254,254,254],"ffac");
        assert!(matches!(decode_arithmetic(&huge,u64::MAX),Err(Error::Limit(_))));
    }
    #[test]fn generic_decode_malformed_and_mmr(){
        let data=fixture(13,8,0,&[3,255,253,255,2,254,254,254],"c8bddaa7e0696a8f21c215feff7fffac");
        for end in 0..data.len(){assert!(decode_arithmetic(&data[..end],MAX_GENERIC_WORK).is_err());}
        let mut trailing=data.clone();trailing.push(0);
        assert!(decode_arithmetic(&trailing,MAX_GENERIC_WORK).is_err());
        let mut bad=data.clone();let last=bad.len()-1;bad[last]=0xad;
        assert!(decode_arithmetic(&bad,MAX_GENERIC_WORK).is_err());
        let mmr=fixture(13,8,1,&[],"ffac");
        assert!(matches!(decode_arithmetic(&mmr,MAX_GENERIC_WORK),Err(Error::Unsupported(_))));
    }

    #[test]fn generic_indeterminate_actual_rows_and_extent(){
        let known=fixture(13,8,0,&[3,255,253,255,2,254,254,254],"c8bddaa7e0696a8f21c215feff7fffac");
        let mut wire=known.clone();wire[4..8].copy_from_slice(&10u32.to_be_bytes());
        wire.extend(8u32.to_be_bytes());
        let n=wire.len();wire.extend([0,1,2]);
        let (h,p,used)=parse_indeterminate(&wire).unwrap();
        assert_eq!(used,n);assert_eq!(h.region.height,8);
        assert_eq!(decode_region_body(h,p,MAX_GENERIC_WORK).unwrap(),decode_region(&known,MAX_GENERIC_WORK).unwrap());
        assert!(parse_segment(&wire,true).is_err());
        for k in 0..n{assert!(parse_indeterminate(&wire[..k]).is_err());}
        for rows in [0u32,11,u32::MAX]{
            let mut bad=wire[..n].to_vec();bad[n-4..].copy_from_slice(&rows.to_be_bytes());
            assert!(parse_indeterminate(&bad).is_err());
        }
        let mut bad=wire[..n].to_vec();bad[n-5]=0xad;
        assert!(parse_indeterminate(&bad).is_err());
        assert!(matches!(parse_indeterminate(&fixture(13,8,1,&[],"000000000008")),Err(Error::Unsupported(_))));
    }
    #[test]fn generic_dispatch_arithmetic_reference(){
        let body=fixture(13,8,0,&[3,255,253,255,2,254,254,254],"c8bddaa7e0696a8f21c215feff7fffac");
        let a=decode_arithmetic(&body,MAX_GENERIC_WORK).unwrap();
        let b=decode_region(&body,MAX_GENERIC_WORK).unwrap();
        assert_eq!(a.bitmap,b.bitmap);assert_eq!(a.region,b.region);
        assert_eq!(b.stats,DecodeStats::Arithmetic{decisions:104,copied_rows:0});
        assert_eq!(b.bitmap.packed(),unhex("9130e0e00000e0e091304a50aaa85b48"));
        assert!(decode_region(&body,13*8*17-1).is_err());
    }
    #[test]fn generic_dispatch_mmr_optional_marker(){
        for code in ["f0","ff","f0010010","f001001f"]{
            let data=fixture(13,4,1,&[],code);
            let r=decode_region(&data,MAX_GENERIC_WORK).unwrap();
            assert_eq!((r.region.width,r.region.height,r.region.x,r.region.y),(13,4,2,3));
            assert_eq!(r.region.op,bitmap::ComposeOp::Xor);
            assert_eq!(r.bitmap.packed(),[0;8]);
            let mut modes=[0;9];modes[5]=4;
            assert_eq!(r.stats,DecodeStats::Mmr{mode_counts:modes,encoded_bits:if code.len()==8{28}else{4},eofb_present:code.len()==8});
            assert!(decode_arithmetic(&data,MAX_GENERIC_WORK).is_err());
        }
    }
    #[test]fn generic_dispatch_mmr_libtiff_reference(){
        // Pillow 12.3.0 / libtiff 4.7.1, 23x9, PhotometricInterpretation=1,
        // one Group 4 strip, source and decoded TIFF bytes match. The
        // second fixture removes exactly the final 24-bit EOFB.
        let no="26b91d1745d11d1745d11f576169690413082b4820bf49249a097fff1082fb5fb4474924974b61584135aa5fb6124b15d826c24a95d86125";
        let yes=format!("{no}001001");
        let expected=unhex("d2525a4a9528aaaa14aaa8544a94a8525a4a924d9232266663318c");
        for (code,present) in [(no,false),(yes.as_str(),true)]{
            let data=fixture(23,9,1,&[],code);
            let r=decode_region(&data,MAX_GENERIC_WORK).unwrap();
            assert_eq!(r.bitmap.packed(),expected.as_slice());
            match r.stats{
                DecodeStats::Mmr{mode_counts,encoded_bits,eofb_present}=>{
                    assert_eq!(eofb_present,present);assert_eq!(encoded_bits,448+if present{24}else{0});
                    assert!(mode_counts[1]>0);
                }
                _=>panic!("expected MMR"),
            }
        }
    }
    #[test]fn generic_dispatch_mmr_composition(){
        let data=fixture(13,4,1,&[],"26a09f80080080");
        let r=decode_region(&data,MAX_GENERIC_WORK).unwrap();
        assert_eq!(r.bitmap.packed(),[255,248,255,248,255,248,255,248]);
        let mut dst=Bitmap::new(9,5,false).unwrap();
        let mut budget=bitmap::ComposeBudget::new(14).unwrap();
        dst.compose_region(&r.bitmap,r.region,&mut budget).unwrap();
        assert_eq!(dst.packed(),[0,0,0,0,0,0,0x3f,0x80,0x3f,0x80]);
        assert_eq!(budget.remaining(),0);
    }
    #[test]fn generic_dispatch_mmr_budget_and_errors(){
        let data=fixture(13,4,1,&[],"f0");
        // MMR area*2 + eight input bits + four mode charges + packed copy.
        let work=13*4*2+8+4*32+8*3;
        assert!(matches!(decode_region(&data,work-1),Err(Error::Limit(_))));
        assert!(decode_region(&data,work).is_ok());
        for code in ["","e0","f000","f001","f001001000"]{
            assert!(decode_region(&fixture(13,4,1,&[],code),MAX_GENERIC_WORK).is_err());
        }
        assert!(decode_region(&fixture(13,4,9,&[],"f0"),MAX_GENERIC_WORK).is_err());
        assert!(decode_region(&fixture(13,4,0,&[3,255,253,255,2,254,254,254],"f0"),MAX_GENERIC_WORK).is_err());
    }
}
