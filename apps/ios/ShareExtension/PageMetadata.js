var ExtensionPreprocessingJS = {
  run: function (context) {
    context.completionFunction({ title: document.title, url: document.URL });
  }
};
