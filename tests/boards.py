"""Run with Python Playwright, Pillow and Chrome against npm run dev -- --port 5377."""
from playwright.sync_api import sync_playwright
import io,base64
from PIL import Image
with sync_playwright() as p:
    b=p.chromium.launch(channel='chrome',headless=True)
    pg=b.new_page(viewport={'width':1400,'height':930})
    pg.set_default_timeout(6000)
    pg.on('pageerror',lambda e:print('ERROR',e))
    def main(r):
        t=r.fetch().text().replace('/src/App.svelte','/src/Boards.svelte').replace('target: document','props:{ids:Array.from({length:24},(_,i)=>i+1)},target: document')
        r.fulfill(body=t,content_type='text/javascript')
    pg.route('**/src/main.ts*',main)
    pg.add_init_script('''window.missing=[];window.privateID=0;window.cbs=[];window.calls=[];window.texts=[];
    const orig=CanvasRenderingContext2D.prototype.fillText;
    CanvasRenderingContext2D.prototype.fillText=function(...args){texts.push(args[0]);return orig.apply(this,args)}
    window.__TAURI_INTERNALS__={transformCallback:f=>cbs.push(f)-1,invoke:async (cmd,p)=>{
    if(cmd==='plugin:event|listen'){window.notify=()=>cbs[p.handler]({event:"changed",payload:{}});return 1}
    if(cmd==='board_sources')return p.ids.filter(id=>!missing.includes(id)).map(id=>({id,title:'Bookmark '+id,domain:'example.org',url:'https://example.org/link-'+id,private:privateID===id,pictureRevision:1}));
    if(cmd==='thumbnails')return p.keys.map(([id],i)=>{let c=document.createElement('canvas');c.width=300;c.height=140;let ctx=c.getContext('2d');ctx.fillStyle='rgb('+id+',100,250)';ctx.fillRect(0,0,300,140);return [i,c.toDataURL()]})
    if(cmd==='save_board_png'){window.png=p.image;return true}
    throw Error(cmd)
    }}''')
    pg.goto('http://127.0.0.1:5377')
    btn=lambda s:pg.get_by_role('button',name=s,exact=True)
    pg.get_by_label('New board name').fill('Synthetic')
    btn('Create with 24 selected').click()
    pg.get_by_label('Board layout').select_option('Freeform')
    h=pg.locator('.drag').first
    box=h.bounding_box()
    pg.mouse.move(box['x']+10,box['y']+10)
    pg.mouse.down()
    pg.mouse.move(box['x']+34,box['y']+42,steps=5)
    pg.mouse.up()
    assert pg.locator('article').first.evaluate('el=>[el.style.left,el.style.top]')==['24px','32px']
    h.focus()
    pg.keyboard.press('ArrowRight')
    pg.keyboard.press('Shift+ArrowDown')
    pg.locator('textarea').first.fill('Review it')
    pg.locator('button[title="Pin"]').first.click()
    pg.reload()
    pg.locator('.cover').click()
    h.wait_for()
    assert h.is_disabled()
    assert pg.locator('textarea').first.input_value()=='Review it'
    assert pg.locator('article').first.evaluate('el=>[el.style.left,el.style.top]')==['32px','72px']
    print('Pin and coordinates and annotation survived reload.')
    btn('Export PNG').click()
    btn('Export 24 links').click()
    pg.wait_for_function('window.png')
    buff=base64.b64decode(pg.evaluate('png'))
    img=Image.open(io.BytesIO(buff))
    assert img.size==(3020,6792)
    assert img.getpixel((530,480))[:3]==(1,100,250)
    assert img.getpixel((2490,6192))[:3]==(24,100,250)
    assert pg.evaluate("texts.includes('https://example.org/link-24') && texts.includes('Review it')")
    print('PNG',len(buff),img.size,'first and last high-res previews and attribution checked')
    pg.evaluate("missing=[2]; privateID=3;window.png=null;texts=[];notify()")
    pg.get_by_text('Source unavailable').wait_for()
    btn('Export PNG').click()
    btn('Export 22 links').click()
    pg.wait_for_function('window.png')
    assert pg.evaluate("!texts.includes('Bookmark 2')&&!texts.includes('Bookmark 3')")
    print('Missing and private links skipped in export')
    btn('Present').click()
    btn('Present 22 links').click()
    assert pg.locator('article').count()==22
    pg.evaluate("notify()")
    pg.get_by_text('Presentation paused',exact=False).wait_for()
    btn('Exit presentation').click()
    field=pg.locator('textarea').first
    field.focus()
    pg.evaluate("notify()")
    print('Annotation still focused after change:',field.evaluate('el=>el===document.activeElement'))
    assert field.evaluate('el=>el===document.activeElement')
    b.close()
