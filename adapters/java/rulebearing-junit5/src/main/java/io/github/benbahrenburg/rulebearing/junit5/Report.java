package io.github.benbahrenburg.rulebearing.junit5;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.util.ArrayList;
import java.util.List;
import javax.xml.XMLConstants;
import javax.xml.parsers.DocumentBuilderFactory;
import javax.xml.parsers.ParserConfigurationException;
import org.w3c.dom.Document;
import org.w3c.dom.Element;
import org.w3c.dom.Node;
import org.xml.sax.SAXException;
import org.xml.sax.helpers.DefaultHandler;

/** Reads what {@code rulebearing cruise --output-type junit} prints. */
final class Report {
  private static final String CLASS_PREFIX = "rulebearing.";

  private Report() {}

  static List<RuleResult> read(byte[] xml) {
    List<RuleResult> results = new ArrayList<>();
    for (Element testCase : descendants(parse(xml), "testcase")) {
      List<String> problems = new ArrayList<>();
      for (String kind : List.of("failure", "error")) {
        for (Element problem : descendants(testCase, kind)) {
          problems.add(problem.getAttribute("message"));
        }
      }
      List<String> output = new ArrayList<>();
      for (Element text : descendants(testCase, "system-out")) {
        output.add(text.getTextContent());
      }
      String family = testCase.getAttribute("classname");
      results.add(
          new RuleResult(
              testCase.getAttribute("name"),
              family.startsWith(CLASS_PREFIX) ? family.substring(CLASS_PREFIX.length()) : family,
              problems,
              String.join("\n", output)));
    }
    return List.copyOf(results);
  }

  private static Element parse(byte[] xml) {
    try {
      DocumentBuilderFactory factory = DocumentBuilderFactory.newInstance();
      factory.setFeature(XMLConstants.FEATURE_SECURE_PROCESSING, true);
      factory.setFeature("http://apache.org/xml/features/disallow-doctype-decl", true);
      var builder = factory.newDocumentBuilder();
      builder.setErrorHandler(new DefaultHandler());
      Document document = builder.parse(new ByteArrayInputStream(xml));
      return document.getDocumentElement();
    } catch (ParserConfigurationException | SAXException | IOException e) {
      throw new RulebearingException(
          "The binary did not print a junit report ("
              + e.getMessage()
              + "). Fix: check that RULEBEARING_BINARY or the binary option names rulebearing.",
          e);
    }
  }

  private static List<Element> descendants(Element parent, String name) {
    var nodes = parent.getElementsByTagName(name);
    List<Element> elements = new ArrayList<>();
    for (int i = 0; i < nodes.getLength(); i++) {
      Node node = nodes.item(i);
      if (node instanceof Element) {
        elements.add((Element) node);
      }
    }
    return elements;
  }
}
