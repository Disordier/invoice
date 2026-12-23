<?xml version="1.0"?>
<xsl:stylesheet version="1.1" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:f="http://ivaservizi.agenziaentrate.gov.it/docs/xsd/fatture/v1.2">
<xsl:output method="html" indent="no"/>
<xsl:decimal-format name="it" decimal-separator="," grouping-separator="."/>
<xsl:template name="date">
  <xsl:param name="iso"/>
  <xsl:param name="year" select="substring($iso, 1, 4)"/>
  <xsl:value-of select="concat(substring($iso, 9, 2), '/', substring($iso, 6, 2), '/', $year)"/>
</xsl:template>
<xsl:template match="/">
<html><head><style>div > p { margin: 0 }</style></head><body>
<xsl:for-each select="f:FatturaElettronica/FatturaElettronicaBody">
  <h1 class="n{position()}"><xsl:value-of select="DatiGenerali/DatiGeneraliDocumento/Numero"/></h1>
  <time><xsl:call-template name="date">
    <xsl:with-param name="iso" select="DatiGenerali/DatiGeneraliDocumento/Data"/>
  </xsl:call-template></time>
  <xsl:for-each select="DatiBeniServizi/DettaglioLinee">
    <xsl:if test="(position( )) > 1"><hr/></xsl:if>
    <p><xsl:value-of select="Descrizione"/>: <xsl:value-of select="format-number(PrezzoTotale * 10, '#.##0,00', 'it')"/>
    <xsl:choose>
      <xsl:when test="AliquotaIVA = current()/../DatiRiepilogo/AliquotaIVA"> ok</xsl:when>
      <xsl:otherwise> ko</xsl:otherwise>
    </xsl:choose></p>
  </xsl:for-each>
</xsl:for-each>
<table border="1"><tr><th>IVA</th></tr><tr><td align="right"><xsl:value-of select="//AliquotaIVA"/></td></tr></table>
<div></div></body></html>
</xsl:template>
</xsl:stylesheet>
