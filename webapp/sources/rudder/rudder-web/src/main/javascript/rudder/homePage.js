/*
*************************************************************************************
* Copyright 2025 Normation SAS
*************************************************************************************
*
* This file is part of Rudder.
*
* Rudder is free software: you can redistribute it and/or modify
* it under the terms of the GNU General Public License as published by
* the Free Software Foundation, either version 3 of the License, or
* (at your option) any later version.
*
* In accordance with the terms of section 7 (7. Additional Terms.) of
* the GNU General Public License version 3, the copyright holders add
* the following Additional permissions:
* Notwithstanding to the terms of section 5 (5. Conveying Modified Source
* Versions) and 6 (6. Conveying Non-Source Forms.) of the GNU General
* Public License version 3, when you create a Related Module, this
* Related Module is not considered as a part of the work and may be
* distributed under the license agreement of your choice.
* A "Related Module" means a set of sources files including their
* documentation that, without modification of the Source Code, enables
* supplementary functions or services in addition to those offered by
* the Software.
*
* Rudder is distributed in the hope that it will be useful,
* but WITHOUT ANY WARRANTY; without even the implied warranty of
* MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
* GNU General Public License for more details.
*
* You should have received a copy of the GNU General Public License
* along with Rudder.  If not, see <http://www.gnu.org/licenses/>.

*
*************************************************************************************
*/
var g_osNames;

const homePage = (
    globalCompliance
  , globalGauge
  , nodeCompliance
  , nodeCount
  , scoreDetails
) => {

  if(globalGauge < 0) { //put placeholder texte
    $("#globalCompliance").html('<div class="placeholder-bar progress m-0 mb-3"></div>');
    $("#globalComplianceStats").html(
      "<p>You only have system rules. They are ignored in global compliance.</p>"+
      "<p>Please go to <a href='/rudder/secure/configurationManager/ruleManagement'>rule management</a> to define your rules.</p>"
    )
  } else {
    $("#globalCompliance").append(buildComplianceBar(globalCompliance));

    var allNodes = nodeCount.active;
    var activeNodes ="<span class='highlight'>" + nodeCount.active + "</span> nodes."
    if (nodeCount.active == 1) {
      activeNodes = "<span class='highlight'>" + nodeCount.active + "</span> node."
    }
    var stats = "Compliance based on "+ activeNodes
    if (nodeCount.pending !== null) {
      allNodes += nodeCount.pending.nodes;
      var pendingNodes = nodeCount.pending.nodes + " nodes"
      var verb = "are"
      if (nodeCount.pending.nodes == 1) {
        pendingNodes = nodeCount.pending.nodes + " node"
        verb = "is"
      }
      stats += "<br>There "+ verb +" also " + pendingNodes + " for which we are still waiting for data (" + nodeCount.pending.percent + "%)."
    }

    $("#globalComplianceStats").html(stats);
  }

  doughnutChart('nodeCompliance', nodeCompliance, nodeCompliance.colors, nodeCompliance.colors.map(x => complianceHoverColors[x]), onClickDoughnuts);

  const complianceContainer = ".node-charts";
  const patchVulnContainer = ".patch-chart";
  const benchmarkContainer = ".security-benchmark-charts";
  const excludedScoreId = "cve";
  const chartContainers = {
    'compliance': complianceContainer,
    'system-updates': patchVulnContainer,
  };
  scoreDetails.forEach(function(score) {
    if (score.scoreId === excludedScoreId) {return;} // We don't want the ‘cve’ chart to be displayed here
    const chartContainer = chartContainers[score.scoreId] ?? benchmarkContainer;
    $(chartContainer).append(
              `<div class="node-chart px-1 px-xl-3">
                <h4 class="px-2 text-center">${score.scoreId === "compliance" ? "By compliance" : score.name}</h4>
                <div class="d-flex align-items-center">
                  <canvas id="score-${score.scoreId}" > </canvas>
                  <div  id="score-${score.scoreId}-legend"></div>
                </div>
              </div>`
    )
    var complianceHColors = score.data.colors.map(x => complianceHoverColors[x]);
    var scoreChart = doughnutChart('score-'+ score.scoreId, score.data, score.data.colors, complianceHColors, onClickDoughnuts);
    var noScoreIndex = score.data.labels.indexOf("No score")
    // Hide no score details, chart is a promise execute only when fulfilled
    if (noScoreIndex !== -1) {
      scoreChart.then(function (sc){
        sc.toggleDataVisibility(noScoreIndex)
        sc.update()
      })
    }
  })

  initBsTooltips();

  // Init Dashboard Elm application
  const mainActivity = document.getElementById("activity-app");
  if (mainActivity != null) {
    const initValues = {
      contextPath: contextPath,
      timeZone: localStorage.getItem('timeZone') ?? 'UTC',
    };

    const app = Elm.Dashboard.init({node: mainActivity, flags: initValues});
    app.ports.errorNotification.subscribe(function (str) {
      createErrorNotification(str)
    });
    app.ports.copy.subscribe(function (str) {
      copy(str);
    });
    app.ports.initTooltips.subscribe(function (msg) {
      setTimeout(function () {
        initBsTooltips();
      }, 600);
    });
  } else {
    document.getElementById("global-info").className = "col";
  }
}

const onClickDoughnuts = (e, active, currentChart, id, data) => {
  if (active[0] !== undefined){
    // we have specific mapping of query filters for scores
    data = (data.labelQueryFilters ?? currentChart.data.labels)[active[0].index]
    const jsonHashSearch =
      { query : {select:"nodeAndPolicyServer",composition:"And"}
      , tab   : "#node_search"
      };
    const nodeListTab = "#node_list"

    switch (id) {
      case 'nodeOs':
        if (g_osNames == undefined) return ;
        const osName = g_osNames[data];
        jsonHashSearch.query.where = [
          { objectType: "node"
          , attribute : "osName"
          , comparator: "eq"
          , value     : osName
          }
        ];
        break;

      case 'nodeAgents':
        jsonHashSearch.query.where = [
          { objectType: "node"
          , attribute : "agentVersion"
          , comparator: "regex"
          , value     : "(\\d+:)?" + data.replace(/\./g, "(\\.|~)") + ".*"
          }
        ];
        break;

      case 'nodeCompliance':
        const jsonHashFilter =
          { score : data
          , tab: nodeListTab
          };
        window.location = contextPath + "/secure/nodeManager/nodes#" + JSON.stringify(jsonHashFilter);
        return;

      default:
        if (id.startsWith("score-")) {
          const defaultScoreId = id.substring(6);
          // We need to replace the first undescore character with ":" in benchmark score ids because the generated URL
          // that uses this id requires ":" as a separator. However, ":" cannot be used directly by default in the id,
          // as it would break js selectors.
          const scoreId = defaultScoreId.startsWith("security-benchmarks_") ? defaultScoreId.replace("_", ":") : defaultScoreId;
          const jsonHashFilter =
            { scoreDetails : {[scoreId]:data}
            , tab: nodeListTab
            };
          window.location = contextPath + "/secure/nodeManager/nodes#" + JSON.stringify(jsonHashFilter);
          return;
        } else return;
      }

      window.location = contextPath + "/secure/nodeManager/nodes#" +  JSON.stringify(jsonHashSearch);
    }
}

const homePageInventory = (
    nodeMachines
  , nodeOses
  , osNames
) => {
  g_osNames = osNames
  doughnutChart('nodeOs', nodeOses, inventoryColors, hoverColors, onClickDoughnuts);
}

const homePageSoftware = (
    nodeAgents
  , count
) => {
  doughnutChart('nodeAgents', nodeAgents, inventoryColors, hoverColors, onClickDoughnuts);
}
