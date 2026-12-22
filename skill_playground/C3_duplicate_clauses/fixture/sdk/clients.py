def web_request(url): return browser.request(url)
def batch_request(url): return worker.request(url)
def batch_timeout(url): return retry_once(batch_request, url)
def web_timeout(url): return retry_once(web_request, url)
