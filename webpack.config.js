const path = require('path');

module.exports = {
    entry: {
        upload: './frontend/src/upload.ts',
        gallery: './frontend/src/gallery.ts',
        slideshow: './frontend/src/slideshow.ts',
    },
    module: {
        rules: [{ test: /\.ts$/, use: 'ts-loader', exclude: /node_modules/ }],
    },
    resolve: {
        extensions: ['.ts', '.js'],
    },
    output: {
        filename: '[name].js',
        path: path.resolve(__dirname, 'assets/js'),
        clean: true,
    },
    devtool: 'source-map',
};
