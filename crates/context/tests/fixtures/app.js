'use strict';
const fs = require('fs');
const { join } = require('./path-utils');

/** Starts it. */
function start(port) {
  const onReady = () => console.log(port);
  return onReady;
}

function Server() {}
Server.prototype.listen = function (port) {
  return port;
};

exports.stop = async (reason) => reason;

const hidden = 1;
module.exports = { start, Server, restart() { return 1; } };
