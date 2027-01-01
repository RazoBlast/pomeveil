// Run in a fresh WebKit page with generated Dashboard.html and sample data.
(()=>{
 const events=[];
 const ok=(v,name)=>{if(!v)throw Error(name)};
 window.webkit={messageHandlers:{pomeveil:{postMessage:msg=>events.push(msg)}}};
 const last=k=>events.filter(x=>x.action===k).at(-1)?.value;
 receive(['local',['{"splash":false}','Draft','']]);
 ok(JSON.parse(last('appearance')).length===14,'settings layout');
 receive(['navigate','4']);ok(current==='settings','native settings');
 for(let i=0;i<6;i++){receive(['swatch',String(i)]);ok(s.accent===Object.keys(swatches)[i],'accent')}
 receive(['segment','12']);ok(s.blur===48&&s.tint===72,'Frosted');
 receive(['slide','181']);ok(s.saturation===81,'slider');
 receive(['toggle','31']);ok(s.reduce,'solid');
 receive(['restore','']);ok(s.accent===desktop.accent,'restore palette');
 receive(['state',{text:'New text',files:[{name:'File.txt',size:21,id:'file'}],tabs:['https://example.com']}]);
 receive(['navigate','1']);ok($('note').value==='Draft','no overwrite');
 $('append').click();$('shareNote').click();ok(last('note')==='Draft\n\nNew text','note text');
 $('exportNote').click();ok(last('export')===last('note'),'share sheet');
 receive(['navigate','2']);receive(['pasteClip','Clip']);$('shareClip').click();ok(last('clip')==='Clip','clipboard');
 receive(['pasteLinks','https://example.com\nhttps://example.org']);$('shareLinks').click();ok(JSON.parse(last('tabs')).length===2,'tabs');
 show('transfer',2);$('inbox').querySelector('button').click();ok(last('download')==='file','file');
 receive(['voice','on']);receive(['offline','']);ok(voice&&!connected(),'independent mic');
 receive(['navigate','3']);$('record').click();ok(last('mic')==='','mic start');
 receive(['mic','on']);receive(['level','4000']);ok($('level').style.width==='50%','meter');
 receive(['mic','off']);receive(['voice','off']);
 show('home');
 const glass=$('glass'), card=$('tiles');
 const offset=()=>card.getBoundingClientRect().top-glass.getBoundingClientRect().top;
 const top=offset();
 ok(glass.clientHeight>=document.body.offsetHeight,'glass covers document');
 window.scrollTo(0,99999);
 ok(scrollY>0&&Math.abs(top-offset())<1,'glass follows bottom scroll');
 window.scrollTo(0,0);
 ok(Math.abs(top-offset())<1,'glass follows top scroll');
 ok(driver,'WebGL');return 'Dashboard checks passed'
})()
