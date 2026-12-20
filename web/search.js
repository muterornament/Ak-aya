"use strict";
const field=document.querySelector("#query");
const options=document.querySelector("#suggestions");
let pending,controller;
if(field&&options){
  field.addEventListener("input",()=>{
    clearTimeout(pending);
    if(controller)controller.abort();
    options.replaceChildren();
    const value=field.value;
    const match=value.match(/(?:^|\s)([\p{L}\p{N}]{2,64})$/u);
    if(!match)return;
    pending=setTimeout(async()=>{
      controller=new AbortController();
      try{
        const response=await fetch("/api/v1/suggest?q="+encodeURIComponent(match[1]),{signal:controller.signal});
        if(!response.ok)return;
        const data=await response.json();
        if(field.value!==value)return;
        for(const term of data.suggestions){
          const opt=document.createElement("option");
          opt.value=value.slice(0,value.length-match[1].length)+term;
          options.append(opt);
        }
      }catch(_){}
    },180);
  });
}
const enabled=document.querySelector("#remember");
const clear=document.querySelector("#clear-local");
const saved=document.querySelector("#saved");
const history=document.querySelector("#history");
const form=document.querySelector("#search-form");
const key="akshaya.local.v1";
function read(){
  try {return JSON.parse(localStorage.getItem(key))||{enabled:false,history:[],saved:[]};}
  catch(_){return {enabled:false,history:[],saved:[]};}
}
function write(data){try{localStorage.setItem(key,JSON.stringify(data));return true;}catch(_){return false;}}
function safeLink(url){
  try{const u=new URL(url,location.origin);return ["http:","https:"].includes(u.protocol)?u.href:null;}catch(_){return null;}
}
function refresh(){
  const data=read();
  if(enabled)enabled.checked=!!data.enabled;
  for(const [el,items] of [[saved,data.saved],[history,data.history]]){
    if(!el)continue;
    el.replaceChildren();
    if(!data.enabled){el.textContent="Local history and saved pages are disabled.";continue;}
    for(const item of (items||[]).slice(0,20)){
      const href=safeLink(typeof item==="string"?"/search?q="+encodeURIComponent(item):item.url);
      if(!href)continue;
      const li=document.createElement("li"),a=document.createElement("a");
      a.href=href;a.rel="noreferrer noopener";a.textContent=typeof item==="string"?item:item.title;
      li.append(a);el.append(li);
    }
  }
}
if(enabled){
  enabled.addEventListener("change",()=>{const data=read();data.enabled=enabled.checked;if(!data.enabled){data.history=[];data.saved=[];}write(data);refresh();});
  clear?.addEventListener("click",()=>{const data=read();data.saved=[];data.history=[];write(data);refresh();});
  form?.addEventListener("submit",()=>{const data=read();if(!data.enabled||!field.value.trim())return;data.history=[field.value,...(data.history||[]).filter(q=>q!==field.value)].slice(0,50);write(data);});
  document.querySelectorAll("[data-save-url]").forEach(btn=>btn.addEventListener("click",()=>{
    const data=read();
    if(!data.enabled){btn.textContent="Enable local saving below";return;}
    const url=safeLink(btn.dataset.saveUrl);if(!url)return;
    data.saved=[{url,title:btn.dataset.saveTitle},...(data.saved||[]).filter(x=>x.url!==url)].slice(0,100);
    if(write(data)){btn.textContent="Saved";refresh();}
  }));
  refresh();
}
const clock=document.querySelector("#clock");
if(clock){
  const timer=Number(clock.dataset.seconds||0);
  const countdown=clock.dataset.mode==="timer";
  let active=false,start=0,elapsed=0,handle;
  const readout=document.querySelector("#clock-value");
  const button=document.querySelector("#clock-toggle");
  const reset=document.querySelector("#clock-reset");
  function update(){
    const ms=elapsed+(active?performance.now()-start:0);
    const secs=countdown?Math.max(0,Math.ceil(timer-ms/1000)):Math.floor(ms/1000);
    readout.textContent=[Math.floor(secs/3600),Math.floor(secs/60)%60,secs%60].map(n=>String(n).padStart(2,"0")).join(":");
    if(countdown&&secs===0&&active){elapsed=timer*1000;active=false;clearInterval(handle);button.textContent="Start";}
  }
  button.addEventListener("click",()=>{
    if(active){elapsed+=performance.now()-start;active=false;clearInterval(handle);button.textContent="Start";}
    else{if(countdown&&elapsed>=timer*1000)elapsed=0;start=performance.now();active=true;button.textContent="Pause";handle=setInterval(update,100);}
    update();
  });
  reset.addEventListener("click",()=>{active=false;elapsed=0;clearInterval(handle);button.textContent="Start";update();});
  update();
}
const color=document.querySelector("#color-picker");
if(color)color.addEventListener("input",()=>{document.querySelector("#color-value").textContent=color.value.toUpperCase();});
