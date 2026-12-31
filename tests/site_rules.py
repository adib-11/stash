"""Run with Python Playwright and Chrome against npm run dev -- --port 5377."""
from playwright.sync_api import sync_playwright
import sys

with sync_playwright() as p:
    b = p.chromium.launch(channel='chrome', headless=True)
    pg = b.new_page(viewport={'width': 1100, 'height': 1100})
    pg.set_default_timeout(6000)
    errors = []
    pg.on('pageerror', lambda e: errors.append(str(e)))
    pg.add_init_script('''window.calls=[];window.rules=[];
    window.__TAURI_INTERNALS__={transformCallback:()=>1,invoke:async(cmd,p)=>{
      if(cmd==='enrichment_rules'){
        calls.push(p.update);
        if(p.update){
          const [site,level]=p.update;
          if(site.includes('*'))throw 'Enter one website or hostname without wildcards.';
          rules=rules.filter(r=>r[0]!==site);
          if(level)rules.push([site,level]);
        }
        return rules;
      }
      if(cmd==='network_mode')return false;
      if(cmd==='preview_queue')return {limit:4,maximum:4,metadata:0,renders:0};
      if(cmd==='plugin:event|listen')return 1;
      if(cmd==='page')return {total:0,ids:[],changed:[],items:[],groups:[],counts:{}};
      if(cmd==='ai_status')return {ready:true,running:false,done:0,total:0,error:''};
      return null;
    }}''')

    def only(r):
        text = r.fetch().text().replace('/src/App.svelte', '/src/SiteRules.svelte')
        text = text.replace('document.getElementById("app")', 'document.body.appendChild(Object.assign(document.createElement("dialog"),{open:true}))')
        r.fulfill(body=text, content_type='text/javascript')
    pg.route('**/src/main.ts*', only)
    pg.goto('http://127.0.0.1:5377')
    box = pg.get_by_label('Website', exact=True)
    # Keyboard only: type, choose the stricter level, submit.
    box.fill('example.org')
    pg.keyboard.press('Tab')
    pg.keyboard.type('No automatic')
    assert pg.get_by_label('Limit').input_value() == '2'
    box.press('Enter')
    remove = pg.get_by_role('button', name='Remove rule for example.org')
    remove.wait_for()
    assert pg.evaluate('calls') == [None, ['example.org', 2]]
    assert box.input_value() == ''
    assert pg.get_by_role('listitem').locator('span').inner_text().split() == ['example.org', 'No', 'automatic', 'requests']
    box.fill('*.example.org')
    box.press('Enter')
    pg.get_by_role('alert').wait_for()
    assert box.input_value() == '*.example.org' and remove.is_visible()
    if len(sys.argv) > 1:
        pg.screenshot(path=sys.argv[1])
    remove.focus()
    pg.keyboard.press('Enter')
    remove.wait_for(state='detached')
    assert box.evaluate('el => el === document.activeElement')
    assert pg.get_by_role('status').inner_text() == 'Rule for example.org removed'
    assert not errors, errors
    b.close()
print('Website rules checks passed')
