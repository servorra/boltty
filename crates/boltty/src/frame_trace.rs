//! Opt-in latency/idle diagnostics. Records timestamps and counts, never key text.
use std::{fs::{File,OpenOptions},io::Write,time::Instant};

pub struct FrameTrace {
    file:Option<File>,
    started:Instant,
    sequence:u64,
    pending:Vec<(u64,u128)>,
}
impl FrameTrace {
    pub fn from_env()->Result<Self,String>{
        let file=std::env::var_os("BOLTTY_FRAME_TRACE").map(|path|
            OpenOptions::new().create_new(true).write(true).open(path).map_err(|e|e.to_string())).transpose()?;
        let mut trace=Self{file,started:Instant::now(),sequence:0,pending:Vec::new()};
        if let Some(file)=&mut trace.file{
            // Wall clock at the trace's zero, so a driver can line up its own timestamps.
            let unix=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0,|d|d.as_micros());
            let _=writeln!(file,"clock,{unix},0");
        }
        Ok(trace)
    }
    pub fn enabled(&self)->bool{self.file.is_some()}
    pub fn key_event(&mut self){
        if let Some(file)=&mut self.file{
            self.sequence+=1;let time=self.started.elapsed().as_micros();
            let _=writeln!(file,"key,{},{time}",self.sequence);
            self.pending.push((self.sequence,time));
        }
    }
    /// One line per drawn frame from a window that times its draw itself: when it ended, how long it took and how
    /// many layout nodes it laid out (a cached view the frame reused counts as one).
    pub fn drawn(&mut self, draw_micros: u128, nodes: usize) {
        if let Some(file) = &mut self.file {
            let _ = writeln!(
                file,
                "draw,{},{draw_micros},{nodes}",
                self.started.elapsed().as_micros()
            );
        }
    }
    pub fn presented(&mut self){
        if let Some(file)=&mut self.file{
            let time=self.started.elapsed().as_micros();
            let _=writeln!(file,"frame,0,{time}");
            for (sequence,key_time) in self.pending.drain(..){let _=writeln!(file,"latency,{sequence},{key_time},{time},{}",time-key_time);}
        }
    }
}
