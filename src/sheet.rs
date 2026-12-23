//! Bounded, side-effect-free spreadsheet formula evaluator and CSV writer.
use anyhow::{ensure, Result};
pub const ROWS: usize = 128;
pub const COLS: usize = 32;
const DEPTH: usize = 48;
const STEPS: usize = 100_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FormulaError { Syntax, Reference, Cycle, Value, DivideByZero, Limit }
impl FormulaError {
    pub fn label(self) -> &'static str {
        match self {
            Self::Syntax => "#ERROR!", Self::Reference => "#REF!", Self::Cycle => "#CYCLE!",
            Self::Value => "#VALUE!", Self::DivideByZero => "#DIV/0!", Self::Limit => "#LIMIT!",
        }
    }
}
type Number = std::result::Result<f64, FormulaError>;

pub fn validate(cells:&[Vec<String>])->Result<()> {
    ensure!(!cells.is_empty() && cells.len()<=ROWS,"sheet supports 1..128 rows");
    ensure!(cells.iter().all(|row|row.len()<=COLS && row.iter().all(|v|v.len()<=256 && !v.contains('\0'))),"sheet supports 32 columns and 256 bytes per cell");
    Ok(())
}
struct Engine<'a> {
    cells:&'a [Vec<String>],
    cache:Vec<Option<Number>>,
    visiting:Vec<bool>,
    steps:usize,
}
impl<'a> Engine<'a> {
    fn new(cells:&'a [Vec<String>])->Self {
        Self{cells,cache:vec![None;ROWS*COLS],visiting:vec![false;ROWS*COLS],steps:STEPS}
    }
    fn tick(&mut self)->std::result::Result<(),FormulaError>{
        self.steps=self.steps.checked_sub(1).ok_or(FormulaError::Limit)?;
        Ok(())
    }
    fn cell(&mut self,row:usize,col:usize,depth:usize)->Number{
        self.tick()?;
        if depth>DEPTH {return Err(FormulaError::Limit)}
        if row>=ROWS || col>=COLS {return Err(FormulaError::Reference)}
        let i=row*COLS+col;
        if let Some(v)=self.cache[i]{return v}
        if self.visiting[i]{return Err(FormulaError::Cycle)}
        self.visiting[i]=true;
        let s=self.cells.get(row).and_then(|r|r.get(col)).cloned().unwrap_or_default();
        let result=if let Some(expr)=s.strip_prefix('='){
            let mut p=Parser{input:expr.as_bytes(),pos:0,engine:self};
            let v=p.expr(depth+1);
            p.space();
            if v.is_ok() && p.pos!=p.input.len(){Err(FormulaError::Syntax)}else{v.and_then(finite)}
        }else if s.trim().is_empty(){Ok(0.0)}
        else{s.trim().parse::<f64>().map_err(|_|FormulaError::Value).and_then(finite)};
        self.visiting[i]=false;
        self.cache[i]=Some(result);
        result
    }
}
fn finite(n:f64)->Number{if n.is_finite(){Ok(n)}else{Err(FormulaError::Value)}}
struct Parser<'a,'b,'c>{input:&'a [u8],pos:usize,engine:&'b mut Engine<'c>}
impl Parser<'_,'_,'_>{
    fn space(&mut self){while self.input.get(self.pos).is_some_and(u8::is_ascii_whitespace){self.pos+=1}}
    fn eat(&mut self,ch:u8)->bool{self.space();if self.input.get(self.pos)==Some(&ch){self.pos+=1;true}else{false}}
    fn expr(&mut self,d:usize)->Number{
        if d>DEPTH{return Err(FormulaError::Limit)}
        self.engine.tick()?;
        let mut v=self.term(d)?;
        loop{if self.eat(b'+'){v=finite(v+self.term(d)?)?}else if self.eat(b'-'){v=finite(v-self.term(d)?)?}else{break}}
        Ok(v)
    }
    fn term(&mut self,d:usize)->Number{
        let mut v=self.factor(d)?;
        loop{if self.eat(b'*'){v=finite(v*self.factor(d)?)?}else if self.eat(b'/'){let rhs=self.factor(d)?; if rhs==0.0{return Err(FormulaError::DivideByZero)} v=finite(v/rhs)?}else{break}}
        Ok(v)
    }
    fn factor(&mut self,d:usize)->Number{
        if d>DEPTH{return Err(FormulaError::Limit)}
        self.engine.tick()?;
        if self.eat(b'+'){return self.factor(d+1)}
        if self.eat(b'-'){return finite(-self.factor(d+1)?)}
        if self.eat(b'('){let v=self.expr(d+1)?;if !self.eat(b')'){return Err(FormulaError::Syntax)}return Ok(v)}
        self.space();
        let start=self.pos;
        while self.input.get(self.pos).is_some_and(u8::is_ascii_alphabetic){self.pos+=1}
        if self.pos>start {
            let word=std::str::from_utf8(&self.input[start..self.pos]).map_err(|_|FormulaError::Syntax)?.to_ascii_uppercase();
            if self.eat(b'('){
                if !matches!(word.as_str(),"SUM"|"AVG"|"AVERAGE"|"MIN"|"MAX"|"COUNT"|"COUNTA"){return Err(FormulaError::Syntax)}
                let (r1,c1)=self.reference()?;
                if !self.eat(b':'){return Err(FormulaError::Syntax)}
                let (r2,c2)=self.reference()?;
                if !self.eat(b')') || r1>r2 || c1>c2{return Err(FormulaError::Reference)}
                let mut total = 0.0;
                let mut min = f64::INFINITY;
                let mut max = f64::NEG_INFINITY;
                let mut count = 0usize;
                for r in r1..=r2 {
                    for c in c1..=c2 {
                        if matches!(word.as_str(), "COUNT" | "COUNTA") {
                            self.engine.tick()?;
                            let raw = self.engine.cells.get(r).and_then(|row| row.get(c))
                                .map(String::as_str).unwrap_or("");
                            if raw.is_empty() { continue; }
                            if word == "COUNTA" {
                                // Follow references even in counts so cycles stay visible.
                                if raw.starts_with('=') { self.engine.cell(r,c,d+1)?; }
                            } else if !raw.starts_with('=') &&
                                !raw.trim().parse::<f64>().is_ok_and(f64::is_finite) {
                                continue;
                            } else {
                                self.engine.cell(r,c,d+1)?;
                            }
                            count += 1;
                            continue;
                        }
                        let v = self.engine.cell(r,c,d+1)?;
                        match word.as_str() {
                            "MIN" => min = min.min(v),
                            "MAX" => max = max.max(v),
                            _ => total = finite(total + v)?,
                        }
                        count += 1;
                    }
                }
                return finite(match word.as_str() {
                    "AVG" | "AVERAGE" => total / count as f64,
                    "COUNT" | "COUNTA" => count as f64,
                    "MIN" => min, "MAX" => max, _ => total,
                });

            }
            self.pos=start;
            let (r,c)=self.reference()?;
            return self.engine.cell(r,c,d+1)
        }
        while self.input.get(self.pos).is_some_and(|b|b.is_ascii_digit()||*b==b'.'){self.pos+=1}
        if self.pos==start{return Err(FormulaError::Syntax)}
        std::str::from_utf8(&self.input[start..self.pos]).map_err(|_|FormulaError::Syntax)?.parse::<f64>().map_err(|_|FormulaError::Syntax).and_then(finite)
    }
    fn reference(&mut self)->std::result::Result<(usize,usize),FormulaError>{
        self.space();let start=self.pos;let mut col=0usize;
        while let Some(b)=self.input.get(self.pos).copied().filter(u8::is_ascii_alphabetic){
            col=col.checked_mul(26).and_then(|c|c.checked_add((b.to_ascii_uppercase()-b'A'+1) as usize)).ok_or(FormulaError::Reference)?;
            self.pos+=1;if col>COLS{return Err(FormulaError::Reference)}
        }
        if self.pos==start{return Err(FormulaError::Reference)}
        let start=self.pos;let mut row=0usize;
        while let Some(b)=self.input.get(self.pos).copied().filter(u8::is_ascii_digit){
            row=row.checked_mul(10).and_then(|r|r.checked_add((b-b'0') as usize)).ok_or(FormulaError::Reference)?;
            self.pos+=1;if row>ROWS{return Err(FormulaError::Reference)}
        }
        if self.pos==start || row==0{return Err(FormulaError::Reference)}
        Ok((row-1,col-1))
    }
}
pub fn values(cells:&[Vec<String>])->Result<Vec<Vec<String>>>{
    validate(cells)?;
    let mut engine=Engine::new(cells);
    let width=cells.iter().map(Vec::len).max().unwrap_or(0);
    Ok(cells.iter().enumerate().map(|(r,row)|(0..width).map(|c|{
        let raw=row.get(c).map(String::as_str).unwrap_or("");
        if raw.starts_with('='){
            match engine.cell(r,c,0){Ok(n)=>n.to_string(),Err(e)=>e.label().into()}
        }else{raw.to_owned()}
    }).collect()).collect())
}
/// CSV is a values export, not executable formulas. Prefix formula-like text
/// when opened by a spreadsheet; all fields are quoted and quotes escaped.
pub fn csv(cells:&[Vec<String>])->Result<String>{
    let mut out=String::new();
    for row in values(cells)?{
        for (i,cell) in row.iter().enumerate(){
            if i>0{out.push(',')}
            out.push('"');
            let trimmed=cell.trim_start();
            let number=trimmed.parse::<f64>().is_ok_and(|v|v.is_finite());
            if !number && (trimmed.starts_with(|ch:char|matches!(ch,'='|'+'|'-'|'@')) || cell.starts_with(|ch:char|matches!(ch,'\t'|'\r'|'\n'))){out.push('\'')}
            for ch in cell.chars(){if ch=='"'{out.push('"')}out.push(ch)}
            out.push('"');
        }
        out.push_str("\r\n");
    }
    Ok(out)
}
#[cfg(test)]
mod tests{
    use super::*;
    fn row(v:&[&str])->Vec<String>{v.iter().map(|s|s.to_string()).collect()}
    #[test]
    fn count_cells_and_keep_min_max_independent_of_sum() -> Result<()> {
        let cells = vec![
            row(&["9", "", "text", "=A1*2", "=COUNT(A1:D1)", "=COUNTA(A1:D1)"]),
            row(&["1e308", "1e308", "=MAX(A2:B2)", "=MIN(A2:B2)", "=AVERAGE(A1:B1)"]),
            row(&["=COUNTA(A3:B3)", "=COUNT(B3:C3)", "=COUNT(AA1:AF128)"]),
        ];
        let result = values(&cells)?;
        assert_eq!(&result[0][4..], &["2","3"]);
        assert_eq!(result[1][2].parse::<f64>()?, 1e308);
        assert_eq!(result[1][3].parse::<f64>()?, 1e308);
        assert_eq!(result[1][4], "4.5");
        assert_eq!(&result[2][..3], &["#CYCLE!","#CYCLE!","0"]);
        Ok(())
    }

    #[test]
    fn arithmetic_ranges_cycles_and_csv()->Result<()>{
        let cells=vec![row(&["2","3","=SUM(A1:B1)","=A1+B1*2","=AVG(A1:B1)","=MIN(A1:B1)","=MAX(A1:B1)"]),
            row(&["=B2","=A2","=1/0","=A129","=2+","=-(2+3)"," @danger"]),
            row(&["hello","=A3","=SUM(A1:A3)","=1e3","x,\"y\""])];
        let v=values(&cells)?;
        assert_eq!(&v[0][2..], &["5","8","2.5","2","3"]);
        assert_eq!(&v[1][..6], &["#CYCLE!","#CYCLE!","#DIV/0!","#REF!","#ERROR!","-5"]);
        assert_eq!(v[2][1],"#VALUE!");assert_eq!(v[2][2],"#CYCLE!");
        assert!(csv(&cells)?.contains("\"' @danger\""));
        assert!(csv(&cells)?.contains("\"x,\"\"y\"\"\""));
        Ok(())
    }
}
