// Disposable Forge instance and synthetic approval only; Vela is called by Forge.
const assert = require('node:assert/strict');
const {chromium} = require('playwright');
(async () => {
  const origin=process.env.FORGE_TEST_ORIGIN;
  const browser=await chromium.launch({executablePath:process.env.CHROMIUM,chromiumSandbox:process.env.CHROMIUM_NO_SANDBOX !== '1'});
  try {
    const page=await browser.newPage({viewport:{width:1280,height:800}});
    await page.route('**/*', route=>new URL(route.request().url()).origin===origin ? route.continue() : route.abort());
    const errors=[]; page.on('pageerror',error=>errors.push(error.message));
    page.setDefaultTimeout(20000);
    await page.goto(origin);
    await page.getByLabel('Bearer token').fill(process.env.FORGE_TOKEN);
    await page.getByRole('button',{name:'Connect',exact:true}).click();
    await page.locator('#connection-actions').waitFor({state:'visible'});
    await page.evaluate(()=>{location.hash='#/approvals?state=pending'});
    const row=page.locator('#ap-table tr').filter({hasText:'Review synthetic lane'});
    await row.getByText('Vela suggested cat. Approve only after review.',{exact:true}).waitFor();
    await row.getByLabel('Decision note').fill('Reviewed synthetic fixture');
    await row.getByRole('button',{name:'Approve',exact:true}).click();
    await page.getByText('No approvals in this state.',{exact:true}).waitFor();
    await page.evaluate(()=>{location.hash='#/settings'});
    await page.locator('tr[data-key="vela.enabled"]').getByText('true',{exact:true}).first().waitFor();
    await page.evaluate(()=>{location.hash='#/workflows?mode=new'});
    await page.getByRole('button',{name:'Load Vela review example',exact:true}).click();
    await page.waitForFunction(() => document.querySelector('#wf-preview')?.textContent.includes('vela_choice'));
    assert.deepEqual(errors,[]);
    console.log('Forge browser reviewed a real Vela choice and loaded the guided example.');
  } finally {await browser.close();}
})().catch(error=>{console.error(error);process.exitCode=1});
