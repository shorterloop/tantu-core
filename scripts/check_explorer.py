"""Run against the built CLI with Playwright and its Chromium installed."""
from contextlib import contextmanager
import os
from pathlib import Path
import signal
import subprocess
import tempfile

from playwright.sync_api import expect, sync_playwright

root = Path(__file__).resolve().parents[1]
exe = root / "target/release" / ("tantu.exe" if os.name == "nt" else "tantu")


@contextmanager
def session(browser, *args):
    with tempfile.TemporaryDirectory() as work:
        env = dict(os.environ, TMP=work, TEMP=work, TMPDIR=work)
        with subprocess.Popen([exe, *args], stdout=subprocess.PIPE, text=True, env=env) as server:
            page = browser.new_page(viewport={"width": 1440, "height": 900})
            errors = []
            page.on("pageerror", lambda error: errors.append(str(error)))
            try:
                url = server.stdout.readline().strip()
                assert url.startswith("http://127.0.0.1:")
                base, token = url.split("#")
                assert page.request.get(base + "data").status == 403
                assert page.request.get(base + "data", headers={"X-Tantu": "wrong"}).status == 403
                assert page.request.post(base + "data", headers={"X-Tantu": token}).status == 405
                page.goto(url)
                yield page
                assert not errors, errors
            finally:
                page.close()
                if os.name == "nt":
                    server.terminate()
                else:
                    server.send_signal(signal.SIGINT)
                server.wait(timeout=10)


with sync_playwright() as pw:
    browser = pw.chromium.launch()
    with session(browser, "explore", "--no-open") as page:
        expect(page.locator("#status")).to_contain_text("11 nodes")
        expect(page.locator("#name")).to_have_text("Checkout API")
        expect(page.locator("#list button")).to_have_count(11)
        page.screenshot(path=root / "target/explorer.png")
        page.locator("#history").press("Home")
        expect(page.locator("#empty")).to_be_visible()
        expect(page.locator("#list button")).to_have_count(0)
        page.click("#refresh")
        expect(page.locator("#status")).to_contain_text("11 nodes")
        page.select_option("#kind", label="Service")
        expect(page.locator("#list button")).to_have_count(6)
        page.select_option("#kind", index=0)
        page.click("#paths")
        page.select_option("#from", "n2")
        page.select_option("#to", "n10")
        page.click("#finder button")
        expect(page.locator("#route")).to_contain_text("3 hops")
        page.select_option("#from", "n10")
        page.select_option("#to", "n2")
        page.click("#finder button")
        expect(page.locator("#route")).to_contain_text("No directed path")
        page.keyboard.press("Escape")
        page.fill("#query", "billing")
        expect(page.locator("#list button")).to_have_count(2)
        page.click("#list [data-id=n5]")
        expect(page.locator("#name")).to_have_text("Payments")
        page.click("#details .primary")
        expect(page.locator("#status")).to_contain_text("3 nodes")
        page.click("#reset")
        expect(page.locator("#status")).to_contain_text("11 nodes")
        page.check("#compare")
        expect(page.locator("#counts")).to_contain_text("1 added")
        page.check("#changed")
        expect(page.locator("#list button")).to_have_count(1)
        page.click("#edges")
        expect(page.locator("#list button")).to_have_count(2)
        page.select_option("#branch", "fraud-check")
        expect(page.locator("#status")).to_contain_text("12 nodes")
        expect(page.locator("#counts")).to_contain_text("2 added")
        page.click("#nodes")
        page.click("#list [data-id=n12]")
        expect(page.locator("#name")).to_have_text("Risk engine")
        page.uncheck("#compare")
        expect(page.locator("#comparebar")).to_be_hidden()
        page.select_option("#layout", "circle")
        page.click("#in")
        page.click("#fit")
        for width in (320, 390):
            page.set_viewport_size({"width": width, "height": 844})
            page.wait_for_function(
                """() => {
                    const graph = document.querySelector('#cy');
                    const canvas = graph.querySelector('canvas');
                    return canvas && canvas.clientWidth === graph.clientWidth;
                }"""
            )
            assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
        page.screenshot(path=root / "target/explorer-mobile.png", full_page=True)
    with tempfile.TemporaryDirectory() as tmp:
        graph = Path(tmp) / "build.graph"
        subprocess.run([exe, "demo", graph], check=True, stdout=subprocess.DEVNULL)
        original = graph.read_bytes()
        with session(browser, "inspect", graph) as page:
            expect(page.locator("#file")).to_have_text("build.graph")
            expect(page.locator("#status")).to_contain_text("2 nodes")
            page.select_option("#branch", "handoff")
            page.check("#compare")
            expect(page.locator("#counts")).to_contain_text("1 modified")
            page.click("#list [data-id=n1]")
            expect(page.locator("#details")).to_contain_text("Build pending")
            expect(page.locator("#details")).to_contain_text("Build passed")
        assert graph.read_bytes() == original
    browser.close()
    print("Explorer sample, paths, comparisons, file integrity and access checks passed.")
