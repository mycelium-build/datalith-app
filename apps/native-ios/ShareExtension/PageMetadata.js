// Safari supplies the current page title and metadata without fetching the page again.
var ExtensionPreprocessingJS = {
  run: function (arguments) {
    function meta(selector) {
      var element = document.querySelector(selector);
      return element ? element.content : "";
    }
    arguments.completionFunction({
      title: document.title,
      url: document.URL,
      author: meta('meta[name="author"]'),
      description: meta('meta[name="description"]'),
      image: meta('meta[property="og:image"]'),
      selection: String(window.getSelection() || "")
    });
  }
};
