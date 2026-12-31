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
          if(site.includes('*')&&site!=='*'||window.fail)throw 'Enter one website or hostname without wildcards.';
          rules=rules.filter(r=>r[0]!==site);
          if(level!==null)rules.push([site,level]);
        }
        return rules;
      }
      if(cmd==='site_limit'){calls.push(p.urls);return p.urls.includes('limited.test')?2:0}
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
    default = pg.get_by_label('All other websites')
    default.select_option('Allow everything')
    default.select_option('No automatic requests')
    pg.get_by_text('Default saved').wait_for()
    assert pg.evaluate('calls').pop() == ['*', 2] and default.input_value() == '2'
    # The default is not listed as a website, and a website can still be allowed.
    assert pg.get_by_role('listitem').count() == 0
    box.fill('open.test')
    pg.get_by_label('Limit').select_option('Allow everything')
    box.press('Enter')
    pg.get_by_role('listitem').filter(has_text='Allow everything').wait_for()
    # A failed save shows the setting that still applies.
    pg.evaluate('window.fail=true')
    default.select_option('No browser previews')
    pg.get_by_role('alert').wait_for()
    assert default.input_value() == '2'
    pg.evaluate('window.fail=false')
    default.select_option('Allow everything')
    pg.wait_for_function("JSON.stringify(calls.at(-1))==='[\"*\",null]'")

    # The save dialog explains a limit before anything is saved.
    pg.unroute('**/src/main.ts*')
    pg.reload()
    pg.get_by_role('button', name='Save a link').first.click()
    links = pg.locator('dialog textarea').first
    links.fill('limited.test')
    note = pg.get_by_text('Website rules: no automatic requests for this link.')
    note.wait_for()
    if len(sys.argv) > 2:
        pg.screenshot(path=sys.argv[2])
    links.fill('open.test')
    note.wait_for(state='detached')
    assert not errors, errors
    b.close()
print('Website rules checks passed')
